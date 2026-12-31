//! Speed, tone and volume: how they are asked for, and whether they were applied.

use std::sync::atomic::Ordering;

use ffi_espeak::{ErrorEspeak, SettingEspeak};

use super::{
    ErrorEngineSpeech, Espeak, Order, SETTING_APPLIED, SETTING_FAILED, SETTING_PENDING, Shared,
    error_sending_order,
};

impl Espeak {
    /// A clone for control from another thread; create and destroy outside input. It admits a
    /// validated adjustment without calling c, reserving, or interrupting the current voice. It is
    /// applied in FIFO order before the later texts and survives ordinary cuts. It does not change
    /// a phrase in progress: the caller may cut explicitly if it needs to.
    /// # Errors
    /// Returns terminal state, full queue, or exhaustion of requests, without changing the cut.
    pub fn adjust(&mut self, setting: SettingEspeak) -> Result<u64, ErrorEngineSpeech> {
        if let Some(error) = self.shared_value.error() {
            return Err(error);
        }
        let submission = self
            .last_request_setting
            .checked_add(1)
            .ok_or(ErrorEngineSpeech::IdentifiersExhausted)?;
        let slot_index = self.shared_value.setting(submission);
        let previous = slot_index.id.load(Ordering::Acquire);
        let current_status = slot_index.current_status.load(Ordering::Acquire);
        if previous != 0
            && (current_status == SETTING_PENDING
                || (current_status == SETTING_FAILED
                    && previous > self.shared_value.setting_notified.load(Ordering::Acquire)))
        {
            return Err(ErrorEngineSpeech::QueueFull);
        }
        self.orders
            .transmit_message(Order::Setting {
                submission,
                setting,
            })
            .map_err(|error| error_sending_order(&error))?;
        slot_index
            .current_status
            .store(SETTING_PENDING, Ordering::Relaxed);
        slot_index.id.store(submission, Ordering::Release);
        self.last_request_setting = submission;
        self.wake.unpark();
        Ok(submission)
    }

    /// Confirms successful application in c; admitting a request does not confirm it yet.
    /// # Errors
    /// Only queries the window of the last `orders + blocks_pcm + 2` requests. Rejects ids that
    /// were not admitted or were recycled; a later success does not confirm a failure.
    /// `SettingFailed` keeps the identity; its cause is delivered once per pull as `FailureSetting`,
    /// even if this function has not been queried yet.
    pub fn setting_applied(&self, submission: u64) -> Result<bool, ErrorEngineSpeech> {
        if submission == 0 || submission > self.last_request_setting {
            return Err(ErrorEngineSpeech::RequestSettingInvalidates);
        }
        if let Some(error) = self.shared_value.error() {
            return Err(error);
        }
        let slot_index = self.shared_value.setting(submission);
        if slot_index.id.load(Ordering::Acquire) != submission {
            return Err(ErrorEngineSpeech::RequestSettingInvalidates);
        }
        match slot_index.current_status.load(Ordering::Acquire) {
            SETTING_APPLIED => Ok(true),
            SETTING_FAILED => Err(ErrorEngineSpeech::SettingFailed { submission }),
            _ => Ok(false),
        }
    }
}

pub(super) fn apply_setting(
    submission: u64,
    setting: SettingEspeak,
    shared_value: &Shared,
    apply: impl FnOnce(SettingEspeak) -> Result<(), ErrorEspeak>,
) -> Result<(), ErrorEspeak> {
    apply(setting)?;
    shared_value
        .setting(submission)
        .current_status
        .store(SETTING_APPLIED, Ordering::Release);
    Ok(())
}
