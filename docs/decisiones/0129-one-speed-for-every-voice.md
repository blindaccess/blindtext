# 0129. One speed for every voice

Date: 2026-12-24. Points `f10.008`, `f10.017` and `f12.041`.

## Context

The review of the eSpeak phase found that the reader had no way to change its
speed. The engine accepted it (`f10.006`), but eSpeak always spoke at 175
words per minute. Only Daniela had an option, on the command line.

The user listened to eSpeak at seven speeds on 2026-12-24 and understood up
to 375 words per minute.

## Decision

- The `speech-rate` preference (`velocidad`) goes from 80 to 450 words per
  minute, the range of eSpeak without its accelerated mode. The default stays
  at 175.
- It counts for every voice. The other ones are not measured in words per
  minute, so they change in the same proportion.
- Above her own speed, Daniela receives half of the increase in her model, and
  shortening her audio gives the rest. Her model alone stops near 1.7 times
  her speed, however much it is asked for
  ([measurement](../mediciones/2026-11-28-velocidad-daniela/README.md)).
- Her options on the command line win over the preference.
- Without Rubber Band only her model speeds up. Since 2026-12-25 the reader
  opens version 2 or 3 of that library, and its installer adds the package of
  each distribution. The reader is installed even if that package fails.

## Consequences

- The reader takes the speed when it starts, like the other preferences.
- Shortening the audio leaves less time to compute the next part. At 375 a
  computer needs to be 1.6 times faster than at 175 to speak without gaps.
- `RHVoice` accepts from half to twice its speed, so it stays at 350.
- Check with each voice.
