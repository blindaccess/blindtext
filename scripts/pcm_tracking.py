"""Checks an f32le stereo capture of how the voice follows the sinks."""

import math
import struct

MAX_BYTES = 4 * 1024 * 1024
VALUES_PHASE = (
    (0.0625, 0.125),
    (0.25, 0.375),
    (0.5, 0.625),
    (0.75, 0.875),
)
FRAMES_GOAL = 512


class ErrorCapture(ValueError):
    """The capture does not meet the expected PCM contract."""


class Tracking:
    """Follows the phases of a capture, one pair of samples at a time."""

    def __init__(self, phase_goal: int, final: bool) -> None:
        self.phase_goal = phase_goal
        self.final = final
        self.phase_current = 0
        self.segment_goal = 0
        self.maximum_goal = 0
        self.goal_complete = False
        self.suffix_silence = False
        self.start_audio = False

    # A pair of samples, which is silence or is of a phase.
    def take(self, couple: tuple[float, float]) -> None:
        if not all(map(math.isfinite, couple)):
            raise ErrorCapture("a sample is not finite")
        if couple == (0.0, 0.0):
            self.take_silence()
            return
        if self.suffix_silence:
            raise ErrorCapture("audio after the final silence")
        try:
            phase = VALUES_PHASE.index(couple) + 1
        except ValueError as error:
            raise ErrorCapture("unknown pcm pair or a mix of phases") from error
        self.start_audio = True
        self.take_phase(phase)

    # Silence only goes before the audio, or at the end of a capture that is already complete.
    def take_silence(self) -> None:
        if not self.start_audio:
            return
        if not self.final or not self.goal_complete:
            raise ErrorCapture("unexpected silence after the start of the audio")
        self.suffix_silence = True
        self.segment_goal = 0

    # The phases go in order, and there is none after the target.
    def take_phase(self, phase: int) -> None:
        if phase > self.phase_goal:
            raise ErrorCapture("phase after the target")
        if phase < self.phase_goal and self.goal_complete:
            raise ErrorCapture("back to an earlier phase after the target")
        if phase < self.phase_current:
            raise ErrorCapture("phases out of order")
        if phase > self.phase_current:
            self.phase_current = phase
            self.segment_goal = 0
        self.segment_goal = self.segment_goal + 1 if phase == self.phase_goal else 0
        self.maximum_goal = max(self.maximum_goal, self.segment_goal)
        self.goal_complete |= self.segment_goal >= FRAMES_GOAL


def analyze_pcm(data: bytes, phase_goal: int, final: bool = True) -> int:
    """Checks the order of the phases and gives back the longest run of the target one.

    Silence is accepted at the start. Before the target phase, only earlier known phases in their
    order are accepted. Any phase after the target is refused, and after the target there is no way
    back. In a final capture, zeros are only accepted at the end, once the target run is complete.
    While it is still recording, zeros after the audio and a length that is not aligned are refused.

    """
    if phase_goal not in (1, 2, 3, 4):
        raise ErrorCapture("the target phase is not in 1..4")
    if len(data) > MAX_BYTES:
        raise ErrorCapture("the capture is over 4 mib")
    if len(data) % 8:
        raise ErrorCapture("the f32le stereo capture is not aligned")
    if not data:
        raise ErrorCapture("empty capture")
    tracking = Tracking(phase_goal, final)
    for couple in struct.iter_unpack("<ff", data):
        tracking.take(couple)
    if final and not tracking.goal_complete:
        raise ErrorCapture("fewer than 512 frames in a row of the target phase")
    return tracking.maximum_goal
