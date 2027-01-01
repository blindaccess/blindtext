"""Normalized cross-correlation that finds a synthesized phrase in the audio of the sink.

`correlate-phrase.py` and `analyze-external-measurement.py` use it. It synthesizes with `espeak-ng`,
the voice of the reader (es-419) and the default speed, cuts the silence at the start as blindtext
does and correlates with the raw f32 stereo that `recording-sink.py --crudo` leaves.

It needs numpy and espeak-ng. Only for the measurements.
"""

from __future__ import annotations

import subprocess
import tempfile
import wave
from pathlib import Path

import numpy as np

FREQUENCY_GRAPH = 48000
# Two channels of four bytes.
FRAME_BYTES = 8


def synthesize(
    phrase: str, espeak: str, frequency: int, template_ms: float, voice: str = "es-419"
) -> np.ndarray:
    """Synthesizes the phrase with espeak-ng, in mono, at the given rate and without the silence at
    the start."""
    with tempfile.TemporaryDirectory() as directory:
        file_path = Path(directory) / "plantilla.wav"
        subprocess.run([espeak, "-v", voice, "-w", str(file_path), phrase], check=True)
        with wave.open(str(file_path)) as wav:
            channels = wav.getnchannels()
            width = wav.getsampwidth()
            origin_state = wav.getframerate()
            data = wav.readframes(wav.getnframes())
    if width != 2:
        raise SystemExit(f"16-bit pcm was expected, got {width * 8}")
    samples = np.frombuffer(data, dtype="<i2").astype(np.float64)
    if channels > 1:
        samples = samples.reshape(-1, channels).mean(axis=1)
    # blindtext's engine omits the exactly-zero samples at the start of each synthesis.
    with_signal = np.flatnonzero(samples)
    if with_signal.size == 0:
        return np.zeros(0)
    samples = samples[with_signal[0] :]
    if frequency != origin_state:
        positions = (
            np.arange(int(len(samples) * frequency / origin_state)) * origin_state / frequency
        )
        samples = np.interp(positions, np.arange(len(samples)), samples)
    if template_ms > 0:
        samples = samples[: max(1, round(template_ms * frequency / 1000))]
    return samples


def read_raw(file_path: str, frequency: int) -> np.ndarray:
    """Reads the raw f32 stereo and gives back the left channel."""
    # Without its last channel the two of them would be read as one, with other times.
    if Path(file_path).stat().st_size % FRAME_BYTES:
        raise SystemExit(f"error: {file_path} ends in the middle of a stereo frame")
    data = np.fromfile(file_path, dtype="<f4")
    return data.reshape(-1, 2)[:, 0].astype(np.float64)


def time_start(file_path: str, argument: int | None) -> int:
    if argument is not None:
        return argument
    with Path(f"{file_path}.inicio").open(encoding="utf-8") as file_item:
        return int(file_item.readline().strip())


def correlation(pattern: np.ndarray, pane: np.ndarray) -> np.ndarray:
    """NCC between the pattern (with a mean of zero) and each place of the window."""
    template = pattern - pattern.mean()
    guideline = float(np.sqrt(np.sum(template * template)))
    length = len(template)
    total = len(pane)
    if guideline == 0.0 or total < length:
        return np.zeros(0)
    extent = 1 << (total + length - 1).bit_length()
    spectrum = np.fft.rfft(pane, extent) * np.conj(np.fft.rfft(template, extent))
    numerator = np.fft.irfft(spectrum, extent)[: total - length + 1]
    summed_total = np.concatenate(([0.0], np.cumsum(pane)))
    sum_squares = np.concatenate(([0.0], np.cumsum(pane * pane)))
    means = (summed_total[length:] - summed_total[:-length]) / length
    variances = (sum_squares[length:] - sum_squares[:-length]) / length - means * means
    deviations = np.sqrt(np.maximum(variances, 0.0)) * np.sqrt(length)
    denominator = deviations * guideline
    with np.errstate(divide="ignore", invalid="ignore"):
        return np.where(denominator > 0.0, numerator / denominator, 0.0)
