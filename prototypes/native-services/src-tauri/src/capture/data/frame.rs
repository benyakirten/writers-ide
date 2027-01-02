use super::{Code, BODY_LIMIT, PLAN_LIMIT};

const HEADER: usize = 32;
const PAYLOAD: usize = 65536 - HEADER;

#[derive(Default)]
pub(super) struct Stream {
    bytes: Vec<u8>,
    total: usize,
}

impl Stream {
    pub(super) fn reserved(&self) -> usize {
        self.total
    }

    pub(super) fn push(
        &mut self,
        attempt: &[u8; 16],
        stream: u16,
        frame: &[u8],
        #[cfg(test)] charge: Option<&super::Charge>,
    ) -> Result<(usize, Option<Vec<u8>>), Code> {
        let (header, payload) = frame.split_at_checked(HEADER).ok_or(Code::InvalidInput)?;
        let kind = if stream == 0 { 1 } else { 2 };
        if header[0] != 1
            || header[1] != kind
            || header[2..18] != *attempt
            || header[18..20] != stream.to_be_bytes()
        {
            return Err(Code::InvalidInput);
        }
        let number = |at| u32::from_be_bytes(header[at..at + 4].try_into().unwrap()) as usize;
        let offset = number(20);
        let total = number(24);
        let length = number(28);
        let limit = if stream == 0 { PLAN_LIMIT } else { BODY_LIMIT };
        if total > limit || payload.len() > PAYLOAD {
            return Err(Code::LimitExceeded);
        }
        let remaining = total.checked_sub(offset).ok_or(Code::InvalidInput)?;
        if offset != self.bytes.len()
            || (self.total != 0 && total != self.total)
            || length == 0
            || length != payload.len()
            || length != remaining.min(PAYLOAD)
        {
            return Err(Code::InvalidInput);
        }
        let next = offset.checked_add(length).ok_or(Code::InvalidInput)?;
        if offset == 0 {
            #[cfg(test)]
            if let Some(charge) = charge {
                charge.stage(total)?;
            }
            self.bytes
                .try_reserve_exact(total)
                .map_err(|_| Code::LimitExceeded)?;
            self.total = total;
        }
        self.bytes.extend_from_slice(payload);
        let complete = (next == total).then(|| std::mem::take(self).bytes);
        Ok((next, complete))
    }
}
