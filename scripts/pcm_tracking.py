"""valida una captura estéreo f32le de seguimiento entre sumideros."""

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
    """la captura no cumple el contrato pcm esperado."""


class Tracking:
    """Sigue las fases de una captura, un par de muestras por vez."""

    def __init__(self, phase_goal: int, final: bool) -> None:
        self.phase_goal = phase_goal
        self.final = final
        self.phase_current = 0
        self.segment_goal = 0
        self.maximum_goal = 0
        self.goal_complete = False
        self.suffix_silence = False
        self.start_audio = False

    # Un par de muestras, que es silencio o es de una fase.
    def take(self, couple: tuple[float, float]) -> None:
        if not all(map(math.isfinite, couple)):
            raise ErrorCapture("muestra no finita")
        if couple == (0.0, 0.0):
            self.take_silence()
            return
        if self.suffix_silence:
            raise ErrorCapture("audio después del silencio final")
        try:
            phase = VALUES_PHASE.index(couple) + 1
        except ValueError as error:
            raise ErrorCapture("par pcm desconocido o mezcla de fases") from error
        self.start_audio = True
        self.take_phase(phase)

    # El silencio solo va antes del audio, o al final de una captura que ya cumplió.
    def take_silence(self) -> None:
        if not self.start_audio:
            return
        if not self.final or not self.goal_complete:
            raise ErrorCapture("silencio inesperado después del inicio de audio")
        self.suffix_silence = True
        self.segment_goal = 0

    # Las fases van en orden, y después de la buscada no hay otra.
    def take_phase(self, phase: int) -> None:
        if phase > self.phase_goal:
            raise ErrorCapture("fase posterior al objetivo")
        if phase < self.phase_goal and self.goal_complete:
            raise ErrorCapture("vuelta a fase anterior después del objetivo")
        if phase < self.phase_current:
            raise ErrorCapture("fases fuera de orden")
        if phase > self.phase_current:
            self.phase_current = phase
            self.segment_goal = 0
        self.segment_goal = self.segment_goal + 1 if phase == self.phase_goal else 0
        self.maximum_goal = max(self.maximum_goal, self.segment_goal)
        self.goal_complete |= self.segment_goal >= FRAMES_GOAL


def analyze_pcm(data: bytes, phase_goal: int, final: bool = True) -> int:
    """valida fases ordenadas y devuelve el mayor tramo objetivo consecutivo.

    se acepta un prefijo de silencio. antes de la fase objetivo se aceptan
    únicamente fases conocidas anteriores y en orden. cualquier fase
    posterior al objetivo se rechaza, y después del objetivo no se permite retroceder.
    en captura final se permiten ceros solo como sufijo de apagado, después de
    completar el tramo objetivo. en sondeo incremental no se permiten ceros
    posteriores a audio ni se acepta una longitud desalineada.
    """
    if phase_goal not in (1, 2, 3, 4):
        raise ErrorCapture("fase objetivo fuera de 1..4")
    if len(data) > MAX_BYTES:
        raise ErrorCapture("captura excede 4 mib")
    if len(data) % 8:
        raise ErrorCapture("captura estéreo f32le desalineada")
    if not data:
        raise ErrorCapture("captura vacía")
    tracking = Tracking(phase_goal, final)
    for couple in struct.iter_unpack("<ff", data):
        tracking.take(couple)
    if final and not tracking.goal_complete:
        raise ErrorCapture("menos de 512 cuadros consecutivos de la fase objetivo")
    return tracking.maximum_goal
