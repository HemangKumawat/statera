//! Slice S5 Inventory Valuation Layers, Reservations & MRP Invariants
//! mirroring `proof/ValuationAndMrp.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::{CompanyId, MinorUnits, Qty};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValuationLayer {
    pub layer_id: u64,
    pub company_id: CompanyId,
    pub rem_qty: Qty,
    pub rem_val_minor: MinorUnits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValuationState {
    pub layers: Vec<ValuationLayer>,
    pub gl_stock_val_minor: MinorUnits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValOutcome {
    Applied,
    RejectedZeroQty,
    RejectedInsufficientLayer,
    RejectedCrossCompany,
}

pub fn sum_layer_val(layers: &[ValuationLayer]) -> MinorUnits {
    layers.iter().map(|l| l.rem_val_minor).sum()
}

/// Mirrors `Statera.ValuationAndMrp.receiveLayer`.
pub fn receive_layer(
    s: &ValuationState,
    layer_id: u64,
    company_id: CompanyId,
    qty: Qty,
    val_minor: MinorUnits,
) -> (ValuationState, ValOutcome) {
    if qty == 0 {
        return (s.clone(), ValOutcome::RejectedZeroQty);
    }
    let mut next = s.clone();
    next.layers.push(ValuationLayer {
        layer_id,
        company_id,
        rem_qty: qty,
        rem_val_minor: val_minor,
    });
    next.gl_stock_val_minor = next.gl_stock_val_minor.saturating_add(val_minor);
    (next, ValOutcome::Applied)
}

/// Mirrors `Statera.ValuationAndMrp.issueFromHeadLayer`.
pub fn issue_from_head_layer(
    s: &ValuationState,
    company_id: CompanyId,
    take_qty: Qty,
) -> (ValuationState, MinorUnits, ValOutcome) {
    if take_qty == 0 {
        return (s.clone(), 0, ValOutcome::RejectedZeroQty);
    }
    let Some((head, rest)) = s.layers.split_first() else {
        return (s.clone(), 0, ValOutcome::RejectedInsufficientLayer);
    };
    if head.company_id != company_id {
        return (s.clone(), 0, ValOutcome::RejectedCrossCompany);
    }
    if head.rem_qty == 0 || take_qty > head.rem_qty {
        return (s.clone(), 0, ValOutcome::RejectedInsufficientLayer);
    }
    let take_val = if take_qty == head.rem_qty {
        head.rem_val_minor
    } else {
        let num = u128::from(head.rem_val_minor) * u128::from(take_qty);
        let q = num / u128::from(head.rem_qty);
        u64::try_from(q).unwrap_or(head.rem_val_minor)
    };
    let mut next_layers = Vec::with_capacity(s.layers.len());
    if take_qty < head.rem_qty {
        next_layers.push(ValuationLayer {
            layer_id: head.layer_id,
            company_id: head.company_id,
            rem_qty: head.rem_qty - take_qty,
            rem_val_minor: head.rem_val_minor - take_val,
        });
    }
    next_layers.extend_from_slice(rest);
    (
        ValuationState {
            layers: next_layers,
            gl_stock_val_minor: s.gl_stock_val_minor.saturating_sub(take_val),
        },
        take_val,
        ValOutcome::Applied,
    )
}

/// Mirrors `Statera.ValuationAndMrp.splitLandedCostTwo`.
pub fn split_landed_cost_two(freight: MinorUnits, w1: u64, w2: u64) -> (MinorUnits, MinorUnits) {
    let total_w = u128::from(w1) + u128::from(w2);
    if total_w == 0 {
        return (freight, 0);
    }
    let s1 = u64::try_from((u128::from(freight) * u128::from(w1)) / total_w).unwrap_or(freight);
    (s1, freight.saturating_sub(s1))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuantSlot {
    pub on_hand: Qty,
    pub reserved: Qty,
    pub quality_hold: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReserveOutcome {
    ReservedOk,
    RejectedQualityHold,
    RejectedZeroQty,
    RejectedInsufficientAvailable,
}

/// Mirrors `Statera.ValuationAndMrp.reserveQuant`.
pub fn reserve_quant(q: QuantSlot, req: Qty) -> (QuantSlot, ReserveOutcome) {
    if q.quality_hold {
        return (q, ReserveOutcome::RejectedQualityHold);
    }
    if req == 0 {
        return (q, ReserveOutcome::RejectedZeroQty);
    }
    if q.reserved.saturating_add(req) > q.on_hand {
        return (q, ReserveOutcome::RejectedInsufficientAvailable);
    }
    (
        QuantSlot {
            reserved: q.reserved + req,
            ..q
        },
        ReserveOutcome::ReservedOk,
    )
}

/// Mirrors `Statera.ValuationAndMrp.addBomEdge` (rejects self-loops and 2-cycles).
pub fn add_bom_edge(edges: &[(u64, u64)], parent: u64, child: u64) -> Option<Vec<(u64, u64)>> {
    if parent == child || edges.iter().any(|&(p, c)| p == child && c == parent) {
        return None;
    }
    let mut out = edges.to_vec();
    out.push((parent, child));
    Some(out)
}

/// Mirrors `Statera.ValuationAndMrp.splitMrpByproductCost`.
pub fn split_mrp_byproduct_cost(
    total_input_cost: MinorUnits,
    byproduct_share_bps: u64,
) -> (MinorUnits, MinorUnits) {
    let clamped = byproduct_share_bps.min(10_000);
    let by_cost =
        u64::try_from((u128::from(total_input_cost) * u128::from(clamped)) / 10_000).unwrap_or(0);
    (total_input_cost.saturating_sub(by_cost), by_cost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_landed_cost_reservation_and_bom_preserve_invariants() {
        let s0 = ValuationState {
            layers: Vec::new(),
            gl_stock_val_minor: 0,
        };
        let (s1, o1) = receive_layer(&s0, 1, 1, 10, 10_000);
        assert_eq!(o1, ValOutcome::Applied);
        assert_eq!(sum_layer_val(&s1.layers), s1.gl_stock_val_minor);

        let (s2, tv, o2) = issue_from_head_layer(&s1, 1, 4);
        assert_eq!(o2, ValOutcome::Applied);
        assert_eq!(tv, 4_000);
        assert_eq!(sum_layer_val(&s2.layers), s2.gl_stock_val_minor);
        assert_eq!(s2.gl_stock_val_minor, 6_000);

        let (a, b) = split_landed_cost_two(1_000, 1, 2);
        assert_eq!(a + b, 1_000);

        let held = QuantSlot {
            on_hand: 10,
            reserved: 0,
            quality_hold: true,
        };
        assert_eq!(reserve_quant(held, 2).1, ReserveOutcome::RejectedQualityHold);

        assert!(add_bom_edge(&[], 1, 1).is_none());
        let e1 = add_bom_edge(&[], 1, 2).expect("edge");
        assert!(add_bom_edge(&e1, 2, 1).is_none());

        let (fin, byp) = split_mrp_byproduct_cost(50_000, 1_500);
        assert_eq!(fin + byp, 50_000);
    }
}
