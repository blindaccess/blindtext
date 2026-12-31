"""Correlación cruzada normalizada para ubicar una frase sintetizada en el audio del sumidero.

Lo usa `correlate-phrase.py` y `analyze-external-measurement.py`. Sintetiza con `espeak-ng` con
la voz
del lector (es-419) y la velocidad por omisión, recorta el silencio inicial como blindtext y
correlaciona contra el crudo estéreo f32 que deja `recording-sink.py --crudo`.

Necesita numpy y espeak-ng. Solo para las mediciones.
"""

from __future__ import annotations

import subprocess
import tempfile
import wave
from pathlib import Path

import numpy as np

FREQUENCY_GRAPH = 48000


def synthesize(
    phrase: str, espeak: str, frequency: int, template_ms: float, voice: str = "es-419"
) -> np.ndarray:
    """sintetiza la frase con espeak-ng y la deja en mono, a la frecuencia pedida y sin el
    silencio inicial."""
    with tempfile.TemporaryDirectory() as directory:
        file_path = Path(directory) / "plantilla.wav"
        subprocess.run([espeak, "-v", voice, "-w", str(file_path), phrase], check=True)
        with wave.open(str(file_path)) as wav:
            channels = wav.getnchannels()
            width = wav.getsampwidth()
            origin_state = wav.getframerate()
            data = wav.readframes(wav.getnframes())
    if width != 2:
        raise SystemExit(f"se esperaba pcm de 16 bits, llegó de {width * 8}")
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
    """lee el crudo estéreo f32 y devuelve el canal izquierdo."""
    data = np.fromfile(file_path, dtype="<f4")
    if data.size % 2 == 0:
        data = data.reshape(-1, 2)[:, 0]
    return data.astype(np.float64)


def time_start(file_path: str, argument: int | None) -> int:
    if argument is not None:
        return argument
    with Path(f"{file_path}.inicio").open(encoding="utf-8") as file_item:
        return int(file_item.readline().strip())


def correlation(pattern: np.ndarray, pane: np.ndarray) -> np.ndarray:
    """NCC entre el patrón (de media cero) y cada posición de la ventana."""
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
