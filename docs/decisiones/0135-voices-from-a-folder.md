# 0135. Voices from a folder

Date: 2026-12-28.

## Decision

- A voice is added by leaving its download in `~/BlindText`, in plain sight, or in the folder of the packages,
  `~/.local/share/blindtext/voces`. The reader looks there when it starts and each time that the key of the voices is
  pressed. Nothing watches the folder.
- Reader+0 saves the next voice and starts the reader again with it, as a reload does, because eSpeak and the neural
  engines have state of the whole process. The new voice says its own name.
- A voice that is not whole is told with what it lacks, and the one that speaks stays.
- The package brings the libraries of RHVoice and ONNX Runtime and the Spanish of RHVoice, so that a voice is one
  download. `scripts/prepare-voice-libraries.sh` builds them from pinned sources and lists them with their sums, and
  only what is in that list is published.
- The folder is read on another thread, because unpacking may take seconds, and the keys do not wait for it.
- What the key chose is newer than the options of the command line, so it wins until the reader is closed.
- A voice keeps the name with which it was saved, also when another quality of it comes or goes. Of several copies,
  one that is whole wins.
- The installer notes each file that it leaves, with its sum. What the user added or changed is never replaced or
  removed. Daniela and the other voices of Piper share one library, which goes away with the last one.

## The voices of Piper

- Piper publishes each voice as one graph, which gives no audio until the whole phrase is ready. The reader splits it
  in memory when it loads, at the input of `dec.conv_pre`, as `split_voice_for_streaming.py` of Piper does. No file is
  written, so there is nothing to keep up to date.
- The number of the speaker stays fixed inside both parts, so a voice of several speakers needs no other change.
- A card with several speakers needs a graph that can choose among them. Without it, every name would be one voice.
- If eSpeak does not have the language of a voice, that voice is not used: it would say other words.
- A graph with another width of the latent, as the `x_low` ones have, is refused.
- `vowel_clusters` of the configuration joins two vowels in one sound, the longest first, as `libpiper` does. A cluster
  that has no identifier in the voice is said vowel by vowel.

## The files that come from outside

- A `.zip` is read whole in memory, with a limit for the file and for its contents. A path that leaves the folder, a
  name that is there twice, a wrong checksum or a cut file refuse it, and nothing of it stays.
- It is unpacked in a hidden folder that takes its name only when it is whole. The `.zip` stays where it was.

## The locks of the keyboard

- Caps Lock and Num Lock say their new state as soon as they are pressed. The key brings the state of before, so
  nothing is asked. When Caps Lock is the key of the reader, the lights are read after its release.

## The login screen of Linux Mint

- LightDM runs the greeter through `greeter-wrapper`, so the reader goes with it, on its same bus, and ends with it.
- That screen belongs to the whole computer. The installer notes which accounts asked for its voice, and it stays
  until the last one leaves it.
- If an update of it fails and what was there cannot come back either, the screen is left without the reader, which
  lets everybody in, and the installer says where the copy is.
- The greeter says nothing when the password is wrong, but it gives the focus to the field again, and the reader says it.
