"""Compare two conversion paths on the same private PipeWire graph."""

from array import array
import json
import math
import os
import subprocess
import tempfile
import time

SOURCE = 22050
RATE = 48000
SINK = "blindtext.audio.nulo"


# Convert two seconds of mono input using adjacent samples and a rational phase.
def linear(samples):
    result = array("f")
    for index in range(2 * RATE):
        left, remainder = divmod(index * SOURCE, RATE)
        delta = samples[left + 1] - samples[left]
        result.append(samples[left] + delta * remainder / RATE)
    return result


# Use identical stereo channels to avoid differences in downmix policy.
def client(mode, rate, extra):
    return ["pw-cat", mode, "--raw", "--channels", "2", "--format", "f32",
            "--rate", str(rate), "--target", SINK, "--properties", extra, "-"]


# Capture the sink after conversion, with no live microphone input.
def capture(samples, rate):
    payload = array("f", (value for value in samples for _ in range(2)))
    command = client("--record", RATE, "{ stream.capture.sink=true node.passive=true }")
    with tempfile.TemporaryFile() as output:
        with subprocess.Popen(command, stdout=output) as monitor:
            try:
                time.sleep(0.6)
                subprocess.run(client("--playback", rate, "{ node.name=probe }"),
                               input=payload.tobytes(), timeout=6, check=True)
                time.sleep(0.3)
                assert monitor.poll() is None
            finally:
                monitor.terminate()
                monitor.wait(timeout=3)
        output.seek(0)
        audio = array("f")
        audio.frombytes(output.read())
    channel = audio[::2]
    start = next(index for index, value in enumerate(channel) if abs(value) > 0.01)
    middle = channel[start + RATE // 2:start + RATE + RATE // 2]
    assert len(middle) == RATE
    return middle


# Estimate amplitude at an integer frequency over one complete second.
def amplitude(samples, frequency):
    step = math.tau * frequency / RATE
    real = math.fsum(x * math.cos(step * i) for i, x in enumerate(samples))
    imaginary = math.fsum(x * math.sin(step * i) for i, x in enumerate(samples))
    return 2 * math.hypot(real, imaginary) / RATE


# Measure passband loss and the first spectral image for each path.
def compare(frequency):
    signal = array("f", (0.5 * math.sin(math.tau * frequency * i / SOURCE)
                         for i in range(2 * SOURCE + 1)))
    results = {}
    for name, data, rate in (("pipewire", signal[:-1], SOURCE), ("linear", linear(signal), RATE)):
        audio = capture(data, rate)
        fundamental = amplitude(audio, frequency)
        image = amplitude(audio, SOURCE - frequency)
        assert fundamental > 0.1
        results[name] = dict(amplitude=fundamental, image=image,
                             image_db=20 * math.log10(max(image, 1e-12) / fundamental))
    print(json.dumps(dict(hz=frequency, results=results)), flush=True)
    return results


# Start the policy manager only inside the existing isolated server.
if __name__ == "__main__":
    os.kill(int(os.environ["BLINDTEXT_PIPEWIRE_PID"]), 0)
    with subprocess.Popen(["wireplumber"], stdout=subprocess.DEVNULL) as manager:
        try:
            time.sleep(2)
            for tone in (1000, 4000, 8000):
                compare(tone)
        finally:
            manager.terminate()
            manager.wait(timeout=5)
