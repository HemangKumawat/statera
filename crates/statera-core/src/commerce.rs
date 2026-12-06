//! Order-to-Cash state machine mirroring `proof/Commerce.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::{CompanyId, MinorUnits, Qty};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Draft,
    Sent,
    Confirmed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SalesOrder {
    pub id: u64,
    pub company_id: CompanyId,
    pub state: OrderState,
    pub ordered_qty: Qty,
    pub gross_total_minor: MinorUnits,
    pub delivered: bool,
    pub invoiced: bool,
    pub invoice_count: u64,
    pub delivery_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderOutcome {
    Transitioned,
    AlreadyDoneNoop,
    RejectedNotConfirmed,
    RejectedZeroQty,
}

/// Mirrors `Statera.Commerce.confirmOrder`.
pub fn confirm_order(o: &SalesOrder) -> (SalesOrder, OrderOutcome) {
    if o.ordered_qty == 0 {
        return (o.clone(), OrderOutcome::RejectedZeroQty);
    }
    match o.state {
        OrderState::Draft | OrderState::Sent => {
            let mut next = o.clone();
            next.state = OrderState::Confirmed;
            (next, OrderOutcome::Transitioned)
        }
        OrderState::Confirmed => (o.clone(), OrderOutcome::AlreadyDoneNoop),
        OrderState::Cancelled => (o.clone(), OrderOutcome::RejectedNotConfirmed),
    }
}

/// Mirrors `Statera.Commerce.deliverOrder` (strictly idempotent).
pub fn deliver_order(o: &SalesOrder) -> (SalesOrder, OrderOutcome) {
    if o.state != OrderState::Confirmed {
        return (o.clone(), OrderOutcome::RejectedNotConfirmed);
    }
    if o.delivered {
        return (o.clone(), OrderOutcome::AlreadyDoneNoop);
    }
    let mut next = o.clone();
    next.delivered = true;
    next.delivery_count = next.delivery_count.saturating_add(1);
    (next, OrderOutcome::Transitioned)
}

/// Mirrors `Statera.Commerce.invoiceOrder` (strictly idempotent, preserves `gross_total_minor`).
pub fn invoice_order(o: &SalesOrder) -> (SalesOrder, OrderOutcome) {
    if o.state != OrderState::Confirmed {
        return (o.clone(), OrderOutcome::RejectedNotConfirmed);
    }
    if o.invoiced {
        return (o.clone(), OrderOutcome::AlreadyDoneNoop);
    }
    let mut next = o.clone();
    next.invoiced = true;
    next.invoice_count = next.invoice_count.saturating_add(1);
    (next, OrderOutcome::Transitioned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_must_confirm_before_deliver_or_invoice_and_both_are_idempotent() {
        let draft = SalesOrder {
            id: 1,
            company_id: 1,
            state: OrderState::Draft,
            ordered_qty: 5,
            gross_total_minor: 59_500,
            delivered: false,
            invoiced: false,
            invoice_count: 0,
            delivery_count: 0,
        };
        assert_eq!(invoice_order(&draft).1, OrderOutcome::RejectedNotConfirmed);
        assert_eq!(deliver_order(&draft).1, OrderOutcome::RejectedNotConfirmed);

        let (conf, oc) = confirm_order(&draft);
        assert_eq!(oc, OrderOutcome::Transitioned);
        let (inv1, oi1) = invoice_order(&conf);
        assert_eq!(oi1, OrderOutcome::Transitioned);
        assert_eq!(inv1.gross_total_minor, conf.gross_total_minor);
        let (inv2, oi2) = invoice_order(&inv1);
        assert_eq!(oi2, OrderOutcome::AlreadyDoneNoop);
        assert_eq!(inv2, inv1);
    }
}
