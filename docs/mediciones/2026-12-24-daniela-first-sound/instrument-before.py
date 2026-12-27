"""Make the benchmark of revision bf2957a7 report when the voice sounds and the silence inside it.

instrument-before.py REPOSITORY
"""

from pathlib import Path
import sys

FOLDER = Path(sys.argv[1], "crates/infrastructure_speech/examples/piper_benchmark")
MEASUREMENT = [
    ("    pub(super) total: Duration,\n", "    pub(super) gap: Duration,\n    pub(super) total: Duration,\n"),
    ("    first_pcm: Option<Instant>,\n    samples: usize,\n",
     "    first_pcm: Option<Instant>,\n    voice: Option<(Instant, Duration)>,\n    gap: Duration,\n    samples: usize,\n"),
    ("            first_pcm: None,\n            samples: 0,\n",
     "            first_pcm: None,\n            voice: None,\n            gap: Duration::ZERO,\n            samples: 0,\n"),
    ("receiver.approve(Instant::now(), pcm.len())", "receiver.approve(Instant::now(), pcm)"),
    ("fn approve(&mut self, currently: Instant, samples: usize) -> AcceptancePcmPiper {\n"
     "        let first_element = *self.first_pcm.get_or_insert(currently);\n"
     "        self.samples += samples;\n",
     """fn length(&self, samples: usize) -> Duration {
        Duration::from_nanos_u128(samples as u128 * 1_000_000_000 / u128::from(self.frequency_hz))
    }

    fn approve(&mut self, currently: Instant, pcm: &[f32]) -> AcceptancePcmPiper {
        let first_element = *self.first_pcm.get_or_insert(currently);
        let elapsed = currently.duration_since(first_element);
        self.gap += elapsed.saturating_sub(self.gap + self.length(self.samples));
        let audible = pcm.chunks(256).position(|frame| frame.iter().any(|sample| sample.abs() > 0.003));
        if let (None, Some(frame)) = (self.voice, audible) {
            let sounds = first_element + self.gap + self.length(self.samples + frame * 256);
            self.voice = Some((sounds, self.gap));
        }
        self.samples += pcm.len();
"""),
    ("let first_element = self.first_pcm.ok_or(ErrorMeasurement::WithoutPcm)?;",
     "let (first_element, before) = self.voice.ok_or(ErrorMeasurement::WithoutPcm)?;"),
    # As in the reader, the audio stops while nothing is left.
    ("audio_pending: produced_value.saturating_sub", "audio_pending: (self.gap + produced_value).saturating_sub"),
    ("            total,\n            samples: self.samples,\n",
     "            gap: self.gap - before,\n            total,\n            samples: self.samples,\n"),
]
EXECUTION = [
    ("primer_pcm_ns,total_ns{column_idle}", "primer_pcm_ns,hueco_ns,total_ns{column_idle}"),
    ('"{},{},{},{},{},{},{}",', '"{},{},{},{},{},{},{},{}",'),
    ("            row_entry.measurement.total.as_nanos()\n",
     "            row_entry.measurement.gap.as_nanos(),\n            row_entry.measurement.total.as_nanos()\n"),
]


# Replace each text exactly once.
def edit(path, changes):
    text = path.read_text(encoding="utf-8")
    for old, new in changes:
        if text.count(old) != 1:
            raise SystemExit(f"{path}: {text.count(old)} matches of {old!r}")
        text = text.replace(old, new)
    path.write_text(text, encoding="utf-8")


edit(FOLDER / "measurement.rs", MEASUREMENT)
edit(FOLDER / "execution.rs", EXECUTION)
