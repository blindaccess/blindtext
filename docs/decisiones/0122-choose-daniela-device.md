# 0122. Choose Daniela's device by measuring

Date: 2026-12-23. It applies d12 on the user's machine and closes f13.009,
f13.010, f13.024 and f39.006. Extended by
[decision 0128](0128-daniela-on-a-graphics-card.md) for graphics cards and by
[decision 0130](0130-daniela-measures-her-pace.md), which counts the time until
the voice instead of the first audio.

## Context

The installer only measured the processor. The device was a manual
preference, and nothing noticed a new driver or a changed machine.

## Decision

- `measure-piper-profile.py --openvino PLUGIN` also measures OpenVINO on
  the processor and on each Intel graphics card or NPU of the kernel. A
  device that fails is left out.
- The rule stays: lowest p99 until the first audio, warm or after rest,
  among the devices that speak faster than real time.
- `choose-daniela-device.py` publishes the profile and saves the winner in
  `daniela-device`. If no device qualifies, it changes nothing.
- The installer also chooses the voice. Over 60 ms at p99, eSpeak navigates
  and Daniela reads. It says so and how to change it.
- A user service repeats the check at login. It compares the hashes of the
  voice, runtime, plugin and benchmark, the driver versions and the machine.
  It only measures after a change, without sound.
- The later check never changes the voice, because the user may have
  chosen it.
- OpenVINO is only used through ONNX Runtime. The layer costs 25 us.

## Verification

- Real installation and layer cost in VM 201.
  [Measurement](../mediciones/2026-12-23-daniela-device/README.md).
- `scripts/choose-daniela-device-tests.py` covers the winner, a failing
  device, each cause of a new measurement and a slow machine.

## Consequences

- A login after a change uses the processor for about two minutes per device.
- The new device is used from the next start of the reader.
- NVIDIA and AMD devices are not candidates yet.
