use std::{cell::Cell, rc::Rc};

use super::super::{
    capacity::{Capacity, Lane, Payload, Reservation, CONTROL_CALLS},
    wire::CONTROL_CAP,
    Clock, DocumentId, ForceToken, ProtocolError,
};
use super::{
    codec::{
        decode_status, decode_workspace, encode_reply, Refusal, Reply, StatusOperation,
        StatusRequest,
    },
    core::{Core, Effect, NativeBinding},
};

/// One ledger per serialized process owner. Keep the charge through delivery,
/// not just through request handling. Framework-owned copies are outside it.
pub(crate) struct ControlCalls {
    capacity: Capacity,
    workspace: Rc<Cell<usize>>,
}

pub(crate) struct Delivery {
    bytes: Vec<u8>,
    _call: Call,
}

impl Delivery {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

struct Call {
    _reservation: Reservation,
    workspace: Option<Rc<Cell<usize>>>,
}

impl Drop for Call {
    fn drop(&mut self) {
        if let Some(workspace) = &self.workspace {
            workspace.set(workspace.get() - 1);
        }
    }
}

impl ControlCalls {
    pub(crate) fn new(capacity: Capacity) -> Self {
        Self {
            capacity,
            workspace: Rc::default(),
        }
    }

    fn reserve(&self, workspace: bool) -> Result<Call, ProtocolError> {
        if workspace && self.workspace.get() >= CONTROL_CALLS - 1 {
            return Err(ProtocolError::Busy);
        }
        // Conservatively reserve both request and reply representations before
        // decode or model mutation (16 KiB per call, 128 KiB at full occupancy).
        let reservation = self.capacity.reserve_call(
            Lane::Control,
            Payload {
                encoded: 2 * CONTROL_CAP,
                decoded: 2 * CONTROL_CAP,
            },
        )?;
        let workspace = workspace.then(|| {
            self.workspace.set(self.workspace.get() + 1);
            self.workspace.clone()
        });
        Ok(Call {
            _reservation: reservation,
            workspace,
        })
    }

    pub(crate) fn workspace<C: Clock>(
        &self,
        core: &mut Core<C>,
        binding: &NativeBinding,
        caller: &DocumentId,
        raw: &[u8],
    ) -> Result<(Delivery, Vec<Effect>), ProtocolError> {
        let call = self.reserve(true)?;
        let result =
            decode_workspace(raw).and_then(|request| core.workspace(binding, caller, request));
        Ok(Self::deliver(call, result))
    }

    pub(crate) fn status<C: Clock>(
        &self,
        core: &mut Core<C>,
        binding: &NativeBinding,
        caller: &DocumentId,
        raw: &[u8],
        token: Option<ForceToken>,
    ) -> Result<(Delivery, Vec<Effect>), ProtocolError> {
        let call = self.reserve(false)?;
        let result =
            decode_status(raw).and_then(|request| core.status(binding, caller, request, token));
        Ok(Self::deliver(call, result))
    }

    /// Verification status can inspect the retained attempt, but cannot act on it.
    pub(crate) fn read_only_status<C: Clock>(
        &self,
        core: &mut Core<C>,
        binding: &NativeBinding,
        raw: &[u8],
    ) -> Result<Delivery, ProtocolError> {
        let call = self.reserve(false)?;
        let request = decode_status(raw)?;
        Self::read_only_delivery(call, core, binding, request)
    }

    pub(crate) fn deliver_read_only_status<C: Clock>(
        &self,
        core: &mut Core<C>,
        binding: &NativeBinding,
        request: StatusRequest,
    ) -> Result<Delivery, ProtocolError> {
        let call = self.reserve(false)?;
        Self::read_only_delivery(call, core, binding, request)
    }

    fn read_only_delivery<C: Clock>(
        call: Call,
        core: &mut Core<C>,
        binding: &NativeBinding,
        request: StatusRequest,
    ) -> Result<Delivery, ProtocolError> {
        if !matches!(
            request.operation,
            StatusOperation::Connect | StatusOperation::Read { .. }
        ) {
            return Err(ProtocolError::InvalidInput);
        }
        let (reply, effects) = core.status(binding, binding.document(), request, None)?;
        debug_assert!(effects.is_empty());
        Ok(Self::deliver(call, Ok((reply, effects))).0)
    }

    fn deliver(
        call: Call,
        result: Result<(Reply, Vec<Effect>), ProtocolError>,
    ) -> (Delivery, Vec<Effect>) {
        let (reply, effects) =
            result.unwrap_or_else(|error| (Reply::Refused(refusal(error)), Vec::new()));
        // The fixed typed replies fit the cap. Still retain model effects if
        // encoding ever fails so accepted native work is not abandoned.
        let bytes = encode_reply(&reply).unwrap_or_else(Self::refused);
        (Delivery { bytes, _call: call }, effects)
    }

    /// Admission refusals are fixed replies and do not admit a payload or a call.
    pub(crate) fn refused(error: ProtocolError) -> Vec<u8> {
        encode_reply(&Reply::Refused(refusal(error))).expect("fixed refusal fits the control cap")
    }
}

fn refusal(error: ProtocolError) -> Refusal {
    match error {
        ProtocolError::InvalidInput => Refusal::Invalid,
        ProtocolError::LimitExceeded => Refusal::Exhausted,
        ProtocolError::Busy => Refusal::Busy,
        ProtocolError::Stale | ProtocolError::Expired => Refusal::Stale,
        ProtocolError::Unavailable | ProtocolError::NotReserved => Refusal::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_cannot_take_status_slot_and_delivery_holds_its_reservation() {
        let capacity = Capacity::default();
        let controls = ControlCalls::new(capacity.clone());
        let workspace: Vec<_> = (0..CONTROL_CALLS - 1)
            .map(|_| controls.reserve(true).unwrap())
            .collect();
        assert!(matches!(controls.reserve(true), Err(ProtocolError::Busy)));
        let status = controls.reserve(false).unwrap();
        let (delivery, effects) = ControlCalls::deliver(status, Err(ProtocolError::Stale));
        assert!(effects.is_empty());
        assert_eq!(
            delivery.bytes(),
            ControlCalls::refused(ProtocolError::Stale)
        );
        let usage = capacity.usage().control;
        assert_eq!(usage.encoded + usage.decoded, 128 * 1024);
        assert!(matches!(controls.reserve(false), Err(ProtocolError::Busy)));
        drop(delivery);
        assert!(controls.reserve(false).is_ok());
        drop(workspace);
        assert_eq!(capacity.usage().control_calls, 0);
        assert_eq!(capacity.usage().control, Payload::default());
    }
}
