use super::{
    DecisionLearning, OperatingMode, Outcome, Probe, ReaderCommand, StateLearning, Step,
    handle_measured, mark, require,
};

pub(super) fn sequence_help(probe: &mut Probe, operation_mode: OperatingMode) -> Outcome<()> {
    let reader_command = if operation_mode == OperatingMode::Focus {
        ReaderCommand::GoToTheCharacterNext
    } else {
        ReaderCommand::GoTOTheWordNext
    };
    for (symbol, released_resource, decision, indicator) in [
        (
            0xff63,
            false,
            DecisionLearning::Describe(None),
            "insert descrita",
        ),
        (
            97,
            false,
            DecisionLearning::Describe(Some(reader_command)),
            "a descrita",
        ),
        (97, true, DecisionLearning::WithoutDescription, "a liberada"),
        (
            0xff63,
            true,
            DecisionLearning::WithoutDescription,
            "insert liberada",
        ),
        (98, false, DecisionLearning::Describe(None), "b descrita"),
        (98, true, DecisionLearning::WithoutDescription, "b liberada"),
    ] {
        probe.step(Step {
            symbol,
            released_resource,
            decision,
            indicator,
        })?;
    }
    Ok(())
}

pub(super) fn sequence_output(probe: &mut Probe) -> Outcome<()> {
    for (symbol, released_resource, decision, indicator) in [
        (
            0xffe3,
            false,
            DecisionLearning::Describe(None),
            "control descrito",
        ),
        (
            0xff1b,
            false,
            DecisionLearning::OutputRequested,
            "escape solicitada",
        ),
        (
            0xff1b,
            true,
            DecisionLearning::WithoutDescription,
            "escape liberada",
        ),
    ] {
        probe.step(Step {
            symbol,
            released_resource,
            decision,
            indicator,
        })?;
    }
    require(
        handle_measured(&mut probe.session)? == StateLearning::Exiting,
        "aprendizaje.escape_partio_combinacion",
    )?;
    mark("captura retenida")?;
    probe.step(Step {
        symbol: 0xffe3,
        released_resource: true,
        decision: DecisionLearning::WithoutDescription,
        indicator: "control liberado",
    })
}

pub(super) fn pair_free(probe: &mut Probe) -> Outcome<()> {
    for (released_resource, indicator) in [(false, "b libre presionada"), (true, "b libre")] {
        probe.step(Step {
            symbol: 98,
            released_resource,
            decision: DecisionLearning::WithoutDescription,
            indicator,
        })?;
    }
    Ok(())
}
