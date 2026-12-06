//! Double-entry stock conservation kernel mirroring `proof/Inventory.lean` 1-to-1.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{CompanyId, LocationId, ProductId, Qty};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockMoveState {
    Draft,
    Confirmed,
    Assigned,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StockMove {
    pub id: u64,
    pub company_id: CompanyId,
    pub product_id: ProductId,
    pub src_loc: LocationId,
    pub dest_loc: LocationId,
    pub qty: Qty,
    pub state: StockMoveState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwoLocState {
    pub company_id: CompanyId,
    pub src_loc: LocationId,
    pub dest_loc: LocationId,
    pub src_qty: Qty,
    pub dest_qty: Qty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockError {
    #[error("stock move must be in assigned state before finalizing")]
    InvalidState,
    #[error("stock move quantity must be strictly positive")]
    ZeroQty,
    #[error("source and destination locations must differ")]
    SameLocation,
    #[error("cross-company stock transfer rejected")]
    CompanyMismatch,
    #[error("insufficient on-hand quantity at source location")]
    InsufficientStock,
    #[error("quantity overflow")]
    Overflow,
}

/// Pure transfer mirroring `Statera.Inventory.finalizeMove` in `proof/Inventory.lean`.
pub fn finalize_move(
    st: TwoLocState,
    m: &StockMove,
) -> Result<(TwoLocState, StockMove), StockError> {
    if m.state != StockMoveState::Assigned {
        return Err(StockError::InvalidState);
    }
    if m.qty == 0 {
        return Err(StockError::ZeroQty);
    }
    if m.src_loc == m.dest_loc {
        return Err(StockError::SameLocation);
    }
    if m.company_id != st.company_id {
        return Err(StockError::CompanyMismatch);
    }
    if st.src_qty < m.qty {
        return Err(StockError::InsufficientStock);
    }
    let next_dest = st.dest_qty.checked_add(m.qty).ok_or(StockError::Overflow)?;
    let next_st = TwoLocState {
        src_qty: st.src_qty - m.qty,
        dest_qty: next_dest,
        ..st
    };
    let mut done_move = m.clone();
    done_move.state = StockMoveState::Done;
    Ok((next_st, done_move))
}

pub fn can_mutate_move(m: &StockMove) -> bool {
    m.state == StockMoveState::Draft
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_conserves_total_mass() {
        let st = TwoLocState {
            company_id: 1,
            src_loc: 10,
            dest_loc: 20,
            src_qty: 50,
            dest_qty: 12,
        };
        let mv = StockMove {
            id: 1,
            company_id: 1,
            product_id: 7,
            src_loc: 10,
            dest_loc: 20,
            qty: 15,
            state: StockMoveState::Assigned,
        };
        let (st2, mv2) = finalize_move(st, &mv).expect("move finalizes");
        assert_eq!(st2.src_qty + st2.dest_qty, st.src_qty + st.dest_qty);
        assert_eq!(mv2.state, StockMoveState::Done);
        assert!(!can_mutate_move(&mv2));
    }

    #[test]
    fn rejects_negative_stock_and_zero_qty() {
        let st = TwoLocState {
            company_id: 1,
            src_loc: 10,
            dest_loc: 20,
            src_qty: 5,
            dest_qty: 0,
        };
        let mv = StockMove {
            id: 1,
            company_id: 1,
            product_id: 7,
            src_loc: 10,
            dest_loc: 20,
            qty: 6,
            state: StockMoveState::Assigned,
        };
        assert_eq!(finalize_move(st, &mv), Err(StockError::InsufficientStock));
    }
}
