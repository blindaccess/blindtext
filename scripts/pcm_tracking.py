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

    pictures = len(data) // 8
    if pictures == 0:
        raise ErrorCapture("captura vacía")

    phase_current = 0
    segment_goal = 0
    maximum_goal = 0
    goal_complete = False
    suffix_silence = False
    start_audio = False

    for left, right in struct.iter_unpack("<ff", data):
        if not math.isfinite(left) or not math.isfinite(right):
            raise ErrorCapture("muestra no finita")
        couple = (left, right)
        if couple == (0.0, 0.0):
            if not start_audio:
                continue
            if not final or not goal_complete:
                raise ErrorCapture("silencio inesperado después del inicio de audio")
            suffix_silence = True
            segment_goal = 0
            continue
        if suffix_silence:
            raise ErrorCapture("audio después del silencio final")

        try:
            phase = VALUES_PHASE.index(couple) + 1
        except ValueError as error:
            raise ErrorCapture("par pcm desconocido o mezcla de fases") from error

        start_audio = True
        if phase > phase_goal:
            raise ErrorCapture("fase posterior al objetivo")
        if phase < phase_goal and goal_complete:
            raise ErrorCapture("vuelta a fase anterior después del objetivo")
        if phase < phase_current:
            raise ErrorCapture("fases fuera de orden")
        if phase > phase_current:
            phase_current = phase
            segment_goal = 0

        if phase == phase_goal:
            segment_goal += 1
            maximum_goal = max(maximum_goal, segment_goal)
            if segment_goal >= FRAMES_GOAL:
                goal_complete = True
        else:
            segment_goal = 0

    if final and not goal_complete:
        raise ErrorCapture("menos de 512 cuadros consecutivos de la fase objetivo")
    return maximum_goal
