# Statera Slice S5 — Clean-room specification: valuation, warehouse, manufacturing, quality

**Status:** primary-source specification. Not an implementation.
**Baseline:** Odoo 19.0 Community (`stock_account`, `stock`, `mrp`, `mrp_account`, `mrp_subcontracting`, `stock_landed_costs`, `stock_picking_batch`, `product_expiry`) read as public LGPL-3 source, plus the public 19.0 user documentation.
**Delta:** Odoo 20.0 Community on the same modules, plus the official September 2026 release notes for Enterprise-only surfaces (Barcode app chrome, Quality, PLM, Shop Floor, MPS).
**Legal boundary:** no Odoo Enterprise (OEL-1.0) source was opened, copied, or quoted. No Sodi, SSTN, or other production database was touched. Algorithms below are rewritten from the public Community behaviour. Identifiers such as `_run_avco` are names of public functions, cited so a reader can re-check them; they are not a paste of the implementation.
**What this document refuses to pretend:** several GitHub issues cited in §5 have an empty public body (title only). Where the body is empty, the title is weak evidence and the algorithm in §§1–4 is the load-bearing source. Confidence is marked when a claim rests on a release-note summary rather than a file that was read.

---

## 0. Dissent, before the model

Three premises in the brief do not survive the public 19.0 and 20.0 trees.

1. **`stock.valuation.layer` is not the 19/20 valuation record.** The model file is absent from `addons/stock_account/models` on both `19.0` and `20.0`. Inventory value lives on `stock.move.value`, with `remaining_qty` / `remaining_value` computed from the on-hand stack, and manual edits live on `product.value`. A leftover help string on `product.product.company_currency_id` still says "valuation layers". That string is stale. Pre-19 layers are the historical design (the model Odoo 18 and earlier posted in real time). Specifying Statera against `SUM(stock_valuation_layer.value)` would re-implement a table Odoo itself deleted.
   Sources: [19.0 `stock_account/models` listing](https://github.com/odoo/odoo/tree/19.0/addons/stock_account/models), [20.0 listing](https://github.com/odoo/odoo/tree/20.0/addons/stock_account/models), [`product.value` on 19.0](https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/product_value.py), [`product.value` on 20.0](https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/product_value.py).

2. **`SUM(layer.value) = GL inventory balance` is not an invariant Odoo 19 maintains.** The official cheat sheet says the opposite on purpose. Before 19, perpetual valuation posted a journal item on every stock move. From 19, the Inventory app tracks value as goods move, and the Accounting app posts when a bill or invoice is posted, plus **one closing entry** that absorbs goods-received-not-invoiced, invoiced-not-delivered, prepaid expenses, deferred revenue, scraps, and manufacturing. The books and the warehouse are allowed to differ during the period. The closing entry is what forces them back together. A Statera proof that they are equal *at every commit* is stronger than Odoo, and it is the right proof. It is not a description of Odoo 19.
   Source: [Valuation cheat sheet — Changes in Odoo 19](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/cheat_sheet.html).

3. **Removal strategy is not a costing method.** FIFO / LIFO / FEFO / Closest location / Least packages choose *which physical unit* is reserved. Standard / AVCO / FIFO choose *which money* leaves. The cheat sheet says LIFO and FEFO "only impact which product is first picked, not the valuation method", and that LIFO valuation is not allowed by IFRS. A warehouse can pick FEFO and value AVCO.
   Sources: [cheat sheet, Costing Methods note](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/cheat_sheet.html), [Removal strategies](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/removal_strategies.html).

A fourth fact, local to this repository, shapes the theorems in §5. `proof/Inventory.lean` already proves `negative_stock_prevented`, and `stock_quants.qty` is `INTEGER NOT NULL CHECK (qty >= 0)`. Odoo allows negative on-hand and then special-cases the cost. Statera should keep the ban. The famous AVCO blow-up is then a theorem that the state cannot arise, not a formula to reproduce.

---

## 1. Inventory valuation and the two accounting standards

### 1.1 The two clocks

Odoo 19 splits one idea into two clocks. Both are configured, and they are independent.

| Clock | Where it is set | What it decides |
| --- | --- | --- |
| Costing method | Product category, `property_cost_method`: `standard`, `average`, `fifo` | How a unit's cost is computed when it moves |
| Accounting method | Product category, `property_valuation`: `periodic` ("Periodic (at closing)") or `real_time` ("Perpetual (at invoicing)") | When that cost becomes a journal entry |
| Anglo-Saxon vs Continental | Company flag `res.company.anglo_saxon_accounting`, copied onto the category as a computed boolean | Whether expense means "purchases by nature" (Continental) or "cost of goods sold" (Anglo-Saxon) |

Sources: cheat sheet [Accounting Methods](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/cheat_sheet.html); category fields in [19.0 `product.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/product.py) and the company-derived flag in [20.0 `product.py`](https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/product.py).

The official 18 → 19 comparison, copied in meaning from the cheat sheet:

| | Odoo 18 | Odoo 19 |
| --- | --- | --- |
| Periodic Continental | Manual closing | Automated closing |
| Periodic Anglo-Saxon | Not supported | Fully supported |
| Perpetual Continental | Real-time entry on every move | Entry at invoice, plus one closing |
| Perpetual Anglo-Saxon | Real-time entry on every move | Entry at invoice, plus one closing |
| Perpetual journal volume | Invoice **and** every stock move | Invoice **and** one closing entry |
| New closing tools | — | Bills to receive, invoices to issue, prepaid expenses, deferred revenue |

"Perpetual" in 19 does **not** mean "a journal entry on the receipt". The cheat sheet's own explanation, for both a goods receipt and a shipment under perpetual valuation: the receipt itself is not posted; inventory value in accounting is updated when the bill or invoice is posted, and again when the Inventory Valuation report generates the closing entry.

Accounts named by the same page:

- Stock account, on the product category (`property_stock_valuation_account_id`), with a company fallback.
- Stock variation, hanging off that stock account (`account_stock_variation_id`). This is the plug for the closing entry.
- Expense or COGS, on the product or category.
- Inventory-loss (shrinkage) account, optional, on the Inventory Loss location. Recommended for Anglo-Saxon.
- Expense account on the stock account, perpetual Continental only.
- Production counterpart, on the Production location, when a manufacturing order should hit a cost-of-production account instead of waiting for the closing entry.

### 1.2 What a valued move is

A done move is incoming (`is_in`) when goods enter a location that should be valued, outgoing (`is_out`) when they leave one, or a dropship (`is_dropship` / `is_dropshipped_returned`) when they go from vendor to customer without an internal location. The valued-type list in 19.0 is `in`, `out`, `dropshipped`, `dropshipped_returned`.
Source: [19.0 `stock_move.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/stock_move.py).

Location types, unchanged between 19.0 and 20.0, from [19.0 `stock_location.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock/models/stock_location.py) and the same selection on 20.0:

| `usage` | Role in the double entry |
| --- | --- |
| `supplier` | Virtual source. Receipts start here. Not a valued internal balance. |
| `customer` | Virtual destination. Deliveries end here. |
| `internal` | Physical stock. This is what valuation sums. |
| `inventory` | Inventory Loss. Counterpart of counts, scraps, and corrections. |
| `production` | Counterpart of manufacturing. Components enter it; finished goods leave it. |
| `transit` | Inter-warehouse and inter-company counterpart. |
| `view` | Hierarchy only. Cannot hold products. |

Every `stock.move` has exactly two locations. Quantity leaves the source and appears at the destination. That is the double entry. Virtual locations are the other side of the entry, the way a clearing account is the other side of a receipt. Statera already proves the quantity form of this (`stock_conservation_on_move`). Valuation has to prove the money form on the same pair of endpoints.

Owner and consignment: a quant whose owner is not the company is not the company's inventory value. The 19/20 valued-qty helpers skip those lines. Consignment is visible in the official docs index ("Consignment: buy and sell stock without owning it") and in the move-line owner check. Statera should treat owner ≠ company as a zero-value quant, not as a missing row.

### 1.3 Where an incoming value comes from

For an incoming move, 19.0 `_get_value_data` fills the value in a fixed priority. Later sources only cover quantity the earlier sources did not cover. This is the whole "price difference / bill vs receipt" mechanism for AVCO and FIFO. It is not a separate layer table.

Priority, from [19.0 `stock_move.py` `_get_value_data`](https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/stock_move.py), with the purchase override in [19.0 `purchase_stock` `stock_move.py`](https://github.com/odoo/odoo/blob/19.0/addons/purchase_stock/models/stock_move.py):

1. **Manual `product.value`.** The latest `product.value` row for this move, at or before the valuation date, replaces the computed value for the whole remaining quantity. A manual edit also suppresses extra costs (landed costs) on that computation.
2. **Posted vendor bills.** For a move tied to a purchase line: sum posted `in_invoice` lines as `round(price_subtotal / currency_rate)` and subtract posted `in_refund` lines the same way. Quantity on the bill is converted into the product UoM. Bills are then allocated across the purchase line's receipts in date/id order, so a bill covers the oldest unbilled receipt first. Only the slice of the bill not already consumed by earlier receipts is applied to this move. If the move's quantity is larger than that slice, the rest falls through.
3. **Production.** If the move is a finished (or by-product) move of a manufacturing order, value is `quantity × price_unit`, and `price_unit` was set by the cost roll-up in §3.3.
4. **The purchase order, not yet billed.** Unit price from the purchase line at the move date, times valued quantity.
5. **A return of an outgoing move.** Value is the original outgoing move's value, scaled by quantity. The returned goods come back at the cost they left at, not at today's average.
6. **Standard price** (product, or the single lot's standard price when lot valuation is on). Description text is "at product's cost".
7. **Extra value** (landed costs and similar), added on top of the quantity already valued, unless step 1 suppressed it.

Dropship unit cost for COGS uses `_get_cogs_price_unit`: if the method is FIFO or AVCO, or some quantity is consigned, COGS is the signed sum of move values divided by the signed valued quantity; otherwise it is the standard price.

### 1.4 The three costing methods

Notation used for the rest of this section.

- Quantities are in the product's reference UoM. Odoo compares them with the UoM rounding, not with raw float equality. Statera should not use floats at all (§6).
- `q` on-hand quantity inside valued internal locations, company-scoped. Lot valuation replaces `q` with the lot's quantity.
- `v` inventory value of that same set.
- `c = v / q` when `q ≠ 0`. This is what the product form calls Cost / Average Cost. For FIFO it is a *display* average of whatever layers remain. The layers themselves keep their own value.
- An incoming move contributes quantity `q_in > 0` and value `v_in` from §1.3.
- An outgoing move contributes quantity `q_out > 0`.

The official worked example is the cheat sheet. Reconstructing the five rows that the page's table still shows after the operation column (receipt of 8, receipt of 4 at a higher price, delivery of 10, receipt of 2 at a lower price):

| Step | Qty in (+) or out (−) | Unit paid |
| --- | ---: | ---: |
| 1 | +8 | 10 |
| 2 | +4 | 16 |
| 3 | −10 | — |
| 4 | +2 | 6 |

**Standard cost.** `c` is a stored constant. It does not change when a receipt is priced at 16 or at 6.

```
v := q · c
```

After each step with `c = 10`: values 80, 120, 20, 40. A manual change of `c` is a `product.value` row storing the new unit cost. In 19.0 the running value is `q · c` and historical outgoing moves are **not** rewritten. In 20.0 a correction replay walks later outgoing moves and sets each outgoing value to `− q_out · c_at_that_date`, then updates the accounting entries of the moves whose value changed. See §1.7.

**AVCO, the live update (both versions).** When a receipt is applied on top of a positive on-hand, and both the previous and the new on-hand are strictly positive:

```
v' = v + v_in
q' = q + q_in
c' = v' / q'
```

Outgoing, while `c` is the current average:

```
v_out = q_out · c
v'    = v − v_out
q'    = q − q_out
c'    = c          # the average does not change on a pure issue
```

The cheat sheet's AVCO column is exactly this: 8×10 → value 80, cost 10; plus 4×16 → value 144, cost 12; minus 10×12 → value 24, cost 12; plus 2×6 → value 36, cost 9.

**AVCO, the non-positive reset (the "negative stock" rule).** If the on-hand *before* the receipt is ≤ 0, both 19.0 `_run_average_batch` and 20.0 `_run_avco` refuse the blended formula. They set:

```
c' = v_in / q_in          # if q_in ≠ 0
v' = c' · q'              # q' = q + q_in, which may still be negative
```

The previous value is discarded. That is deliberate: the historical formula `(v + v_in) / (q + q_in)` explodes when `q` is negative and close to `−q_in` (division by a near-zero quantity, or a nonsense average that then infects every later issue). The reset avoids the division. It does not preserve the money. Whatever value was attached to the oversold units stops influencing `c`. The out moves that already left keep the value they were given at the time, unless a 20.0 correction replay rewrites them.

Worked reset. On-hand `q = −2`, running `v = −20`, `c = 10`. Receipt of 5 at 10 (`v_in = 50`). Blended formula would give `c' = (−20 + 50) / (−2 + 5) = 10`, which happens to look fine. Receipt of 3 at 10 against `q = −2`, `v = −100` (a previous blow-up): blended `c' = (−100 + 30) / 1 = −70`, and the next sale posts a negative cost. The 19/20 reset gives `c' = 10`, `v' = 10 · 1 = 10`. The −100 is gone from the running average. That is the residual leak, and it is why Statera should make `q < 0` unrepresentable instead of picking a reset.

Lot valuation (`lot_valuated`) runs the same recurrence per lot. A receipt that mixes lots splits `v_in` in proportion to each lot's quantity. An issue of a lot is valued at that lot's standard price, not the product's.

**FIFO, consumption.** Remaining stock is a stack of incoming moves ordered by `(date, id)` ascending (oldest first). The stack is built by walking incoming moves **newest first** until their quantities cover `q`, then reversing, so the oldest move is at the front. The oldest move may be only partly remaining (`qty_on_first`).

To value an issue of `q_out`:

```
cost := 0
need := q_out
for each incoming move m on the stack, oldest first:
    take = min(need, m.remaining)
    take_value = m.value · take / m.valued_qty
    cost += take_value
    need -= take
if need > 0:                              # asked for more than on-hand
    cost += need · (last_move.value / last_move.quantity)
    # or, if there is no last move, need · standard_price
```

The cheat sheet's FIFO column: after +8@10 and +4@16 the value is 144 and the *displayed* unit cost is 12 (144/12), but the stack is still `[8 @ 10, 4 @ 16]`. The delivery of 10 consumes 8@10 + 2@16 = 112, and leaves 2@16 = 32, displayed unit cost 16. The next receipt of 2@6 pushes a new layer; displayed unit cost becomes 44/4 = 11. The two layers (2@16 and 2@6) stay distinct. "Adjust Valuation" edits one incoming move's value; it does not smear the change across the stack.
Source for the display rule: cheat sheet, [Total value](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/cheat_sheet.html). Source for the stack walk: [19.0 `_run_fifo` / `_run_fifo_get_stack`](https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/product.py), [20.0 `_get_fifo_value` / `_get_fifo_stack`](https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/product.py).

`remaining_value` of an incoming move:

- FIFO: `(remaining_qty / quantity) · value` when quantity ≠ 0, else 0.
- Standard and AVCO: `remaining_qty · standard_price` (the current cost, not the historical receipt cost).

So under AVCO the per-move "remaining value" is **not** a frozen layer. Only FIFO freezes the receipt's own value. This is why a landed cost that changes an AVCO receipt changes the current average rather than a historical slice, and why a landed cost that changes a fully consumed FIFO receipt changes `move.value` while `remaining_value` stays 0 (§1.6).

When FIFO on-hand is positive, the stored standard price is `total_value / q`. When it is not, the standard price becomes the unit cost of the last incoming move, if that move has one.

### 1.5 Anglo-Saxon price difference (standard cost only)

For AVCO and FIFO the bill **is** the value (priority 2 in §1.3). There is no separate price-difference account.

For **standard cost under Anglo-Saxon**, posting a vendor bill adds two extra journal items, and only then. The function's own comment says it "is used for standard cost method only", and the code skips the line unless `company.anglo_saxon_accounting` and `cost_method == 'standard'`.
Source: [19.0 `purchase_stock` `account_invoice.py`](https://github.com/odoo/odoo/blob/19.0/addons/purchase_stock/models/account_invoice.py), helper [account_move_line.py](https://github.com/odoo/odoo/blob/19.0/addons/purchase_stock/models/account_move_line.py).

```
valuation_unit = convert(standard_price, invoice currency, bill date)
diff_unit      = gross invoice unit price − valuation_unit
amount         = invoice line quantity · diff_unit
```

If `amount` is not zero (in invoice currency) the bill gains:

- a debit of `amount` (company currency) on the category's price-difference account (`property_price_difference_account_id`, mapped through the fiscal position);
- a credit of the same amount on the bill line's own account, so the stock account stays at standard cost.

The stock account is never moved to the supplier's price. The variance is an expense (or an income, if the bill is cheaper than standard). The docstring example above that function still describes a FIFO perpetual entry from before version 19. The code contradicts the docstring. Trust the code: standard cost, Anglo-Saxon, full invoice quantity. The comment that says "only quantities already delivered" is also stale — the helper returns the invoice line quantity.

Purchase-line discounts are **not** a cost component. Public report on 19.0: valuation uses the price before the commercial discount, the bill uses the net price, and the gap is absorbed in accounting rather than in inventory value. The practical repair people use is a negative landed cost, not a core change.
Source: [odoo/odoo#241573](https://github.com/odoo/odoo/issues/241573).

### 1.6 Landed costs

A landed cost is a service product (`Is a Landed Cost`) applied to one or more **validated** receipts. Official split methods, from the [19.0 landed-cost documentation](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/landed_costs.html):

| Method | Share of cost line amount `A` given to receipt line `i` |
| --- | --- |
| Equal | `A / N`, where `N` is the number of eligible lines |
| By Quantity | `A · q_i / Σ q` |
| By Current Cost | `A · former_i / Σ former`, and `former_i` is the move's current value |
| By Weight | `A · (weight_i · q_i) / Σ (weight · q)` |
| By Volume | `A · (volume_i · q_i) / Σ (volume · q)` |

The public implementation (same five keys: `equal`, `by_quantity`, `by_current_cost_price`, `by_weight`, `by_volume`) adds three rules the documentation leaves implicit. Source: [19.0 `stock_landed_cost.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock_landed_costs/models/stock_landed_cost.py), [20.0 same file](https://github.com/odoo/odoo/blob/20.0/addons/stock_landed_costs/models/stock_landed_cost.py).

- Each share is rounded half-up to the currency's rounding. The residual `A − Σ rounded shares` is added to the adjustment line with the greatest id. The rounded shares then sum to `A` exactly. A validation check refuses to post if they do not.
- If the denominator is zero (no weight, no volume, no cost, no quantity), the line falls back to the equal split. A product with an empty weight silently stops being a weight split. This is a known operational failure, discussed on the [Odoo 19 forum thread about per-supplier volume](https://www.odoo.com/forum/help-1/odoo-19-ee-how-to-set-up-per-supplier-cbm-volume-for-landed-cost-by-volume-split-when-same-sku-comes-from-multiple-vendors-with-different-box-sizes-298976): volume is the product's single Volume field, not the vendor's carton.
- 19.0 refuses to build valuation lines unless the product's costing method is FIFO or AVCO (`cost_method not in ('fifo', 'average')` raises "Landed costs can only be applied for products with FIFO or average costing method"). The 19.0 documentation says the same ("must belong to a category using FIFO or AVCO"). Standard-cost products do not absorb landed costs into inventory value on 19.0. 20.0 `get_valuation_lines` drops that gate and that error. It skips only cancelled moves and zero quantity, so a standard-cost receipt can receive a landed-cost line. The 19.0 documentation page still states the FIFO/AVCO requirement; the 20.0 Community file is the wider contract.
- The stock journal entry is built for **`remaining_qty` only**, and only when valuation is `real_time`. Units already issued (`quantity − remaining_qty`) do not get a landed-cost journal item on this path.

That last rule is the already-sold FIFO landed-cost bug. A receipt of 10 is sold down to `remaining_qty = 0`. A freight bill is then validated. The move's value can be recomputed (so the inventory report moves), while the journal entry is empty because the remaining quantity is zero. Inventory value and the stock account diverge, and nothing in the closing entry knows the freight belonged to units already in COGS. Open report: [odoo/odoo#249198](https://github.com/odoo/odoo/issues/249198) ("Landed Cost updates product valuation without creating corresponding journal entry"). The 20.0 file still posts from `remaining_qty`, and it no longer refuses standard cost (the gate above). The other 20.0 delta that landed is per-line targeting: `apply_on_product_ids` on the cost line, so one freight amount can be restricted to some products of a mixed receipt. The split denominators are then computed only over that subset. This matches the release-note claim "landed costs for specific products of a transfer" ([Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes); the field is in the Community file above, so this part is not an Enterprise-only behaviour).

### 1.7 Real-time versus periodic, and what 20.0 changed in the replay

**Periodic (`periodic`).** Receipts, deliveries, scraps, and manufacturing orders do not post stock journals during the period. Bills post to expense by nature (Continental) or to COGS (Anglo-Saxon periodic). At closing, Inventory → the valuation report → Generate Entry posts the stock account against the variation account for the change in inventory value. Accrual menus (Bill to receive, Invoices to be issued, Billed not received, Invoiced not delivered) post the cut-off and reverse it on the first day of the next period. The cheat sheet's continental closing entry reclassifies the period's expense so that, even if Anglo-Saxon COGS was used during the period, the year-end expense represents purchases. The variation is `(stock account this close) − (stock account previous close)` per category: goods for resale, components, finished goods.

**Perpetual (`real_time`).** The bill (or the customer invoice, for the revenue and the COGS) posts the stock movement's accounting. A receipt with no bill yet is not on the balance sheet until the closing entry, which books it to goods-received-not-invoiced (Anglo-Saxon: the GRNI account against inventory variation; Continental: invoices-to-be-received against the purchase expense). A delivery with no invoice books uninvoiced revenue and, under Anglo-Saxon, the COGS against inventory variation. Scrap posts to the loss account only when that account is set on the Inventory Loss location; otherwise it waits for the closing entry. Manufacturing posts component-out and finished-in against the Production location's account only when that account is set.

The reconciliation the cheat sheet actually states, at closing:

```
accounting stock value  =  inventory stock value
```

and the inventory stock value is the value of incoming moves that still have a remaining quantity (FIFO: each at its own value; AVCO and standard: remaining quantity at the current unit cost). It is not `SUM(all historical layer values)` and it is not true between closings.

**Odoo 20.0 replay (Community, read).** Three behavioural changes, all in [20.0 `product.py`](https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/product.py) and [20.0 `stock_move.py`](https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/stock_move.py):

1. **Outgoing `stock.move.value` is negative.** An issue is stored as `−(quantity · cost)`. A receipt stays positive. The 19.0 issue was stored as a positive cost. Any sum across moves has to know which version it is looking at. Manufacturing's 20.0 cost roll-up wraps component values in `abs` for this reason (§3.3).
2. **Correction replay rewrites the future.** Changing a standard price, an AVCO input, or a FIFO receipt as of a date walks every later outgoing move, recomputes it, and calls the accounting-entry update on the moves whose value changed. 19.0 recomputes the *current* average and leaves historical issue values frozen.
3. **FIFO oversold stack.** If on-hand is negative, `_get_fifo_stack(allow_negative=True)` builds the stack from the *outgoing* moves that caused the shortage, with negative remaining quantity. A later receipt fills that stack from the front and adjusts the original issue's value by `filled · (old_unit − new_unit)`. This is the 20.0 backdating of negative-stock FIFO. A plain consumption (not a correction) still refuses the negative stack and extrapolates from the last known price instead.

`product.value` on 20.0 also stores `quantity`, `old_cost`, `new_cost`, `old_value`, `new_value`, a computed `adjustment`, and a link to the journal entry the adjustment posted. 19.0 stored only the new value, the user, and the date.

### 1.8 The invariant Statera should actually prove

Odoo 19's operational invariant, at a closing instant `T`:

```
Σ_i remaining_value_i(T)   =   balance of the stock accounts
                               after the closing entry at T
```

with `remaining_value` defined in §1.4, summed over valued internal locations, excluding consignment. Between closings the right-hand side is allowed to lag.

Statera Slice S5 should prove the stronger form, because the store is the ledger:

```
Σ valued internal quants (qty · unit cost, or Σ open FIFO layers)
    =  Σ journal lines on stock accounts
```

after every committed command, not only at a closing. The closing entry then becomes unnecessary. That is a product decision, not a port of Odoo. It removes the entire class of "inventory report ≠ trial balance" bugs in §5.

---

## 2. Warehouse, routes, barcode, reservation

### 2.1 Push, pull, and the standard routes

A route is an ordered list of rules. From the [routes documentation](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations/use_routes.html):

- A **pull** rule fires on demand (a sale, a reordering rule, a manufacturing component). It creates the move into the demand location. If the source of that move does not have the goods, the previous pull rule fires. The documents are created from the customer backwards; people execute them forwards (pick, then ship).
- A **push** rule fires when goods arrive somewhere, and creates the next transfer. A push does not fire if a pull already created that transfer.

The step counts are warehouse settings, and receipt steps and delivery steps are independent. [Two-step receipt and delivery](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations/receipts_delivery_two_steps.html), [inbound and outbound flows](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations.html):

| Flow | Locations, in execution order | When the quantity becomes available |
| --- | --- | --- |
| 1-step receipt | Vendor → Stock | On validation of the receipt |
| 2-step receipt | Vendor → Input → Stock | Only after the internal transfer into Stock |
| 3-step receipt | Vendor → Input → Quality → Stock | Only after Quality is validated into Stock |
| 1-step delivery | Stock → Customer | Reservation on Stock |
| 2-step delivery | Stock → Output → Customer | Pick reserves Stock; ship empties Output |
| 3-step delivery | Stock → Packing → Output → Customer | Pick, then pack, then ship |

Cross-dock is a route whose pull/push chain sends the receipt's Input (or Stock) to the delivery's Output without a putaway into long-term storage. Make-to-order is a pull route on the product: the sale line's demand creates the purchase or the manufacturing order, and the procured goods are reserved for that demand rather than joining the free pile. Dropship is the valued move of §1.2 whose source is Vendor and whose destination is Customer; no internal quant is created.

Inter-company in 20.0, as described by the release notes and by implementers reading them: a warehouse may resupply from another company's warehouse, and a sales order may deliver from another company's warehouse. The Community location type `transit` is the counterpart. Statera already rejects cross-company stock moves (`cross_company_stock_rejected`). An inter-company flow has to be *two* moves, one in each company, meeting at a transit location, with a valuation on each side. It must not be one move that changes `company_id`.

### 2.2 Putaway

Putaway chooses the destination internal location of a receipt or an internal transfer. [Putaway documentation](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations/putaway.html): rules live on the arrival location and name a product or a category and a destination sublocation. The public implementation sorts rules so that a package-type match outranks a product match, and returns the current location when nothing matches. Storage locations and multi-step routes have to be on before putaway rules do anything, because a one-step receipt has nowhere to redirect inside Stock.
Source: `_get_putaway_strategy` in [19.0 `stock_location.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock/models/stock_location.py).

### 2.3 Reservation

A quant is `(company, product, location, lot, package, owner)` with:

```
available = quantity − reserved_quantity
```

`reserved_quantity` is a stored float. `available_quantity` is computed, not stored. There is **no SQL check** that `reserved_quantity ≤ quantity`, nor that it is ≥ 0. The update path clamps a new reserved value at 0 with `max(0, current + delta)` on the quant row it rewrites, and a separate pass redistributes a negative available across sibling quants of the same product/location/lot/package/owner. Over-reservation is a state the code repairs after the fact, not a state it refuses.
Source: [19.0 `stock_quant.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock/models/stock_quant.py).

Assignment (`_action_assign`) increments `reserved_quantity` and writes `stock.move.line` rows up to the demand. A second transfer can reserve the same units when two assigns interleave: both read `available`, both write `reserved += demand`. That is the double-reservation deadlock class. Odoo then shows two moves as assigned and the quant as negative-available, and the repair pass silently steals from one of them. Statera's single-writer SQLite transaction plus `CHECK (reserved_qty <= qty)` makes the interleaving impossible. The theorem is in §5.

Reservation follows the removal strategy of the location (or the category's forced strategy). It does not follow the costing method.

### 2.4 Removal strategies, including FEFO

From the [removal-strategy table](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/removal_strategies.html):

| Strategy | Orders candidates by | Needs |
| --- | --- | --- |
| FIFO | Earliest incoming date (`in_date` on the quant) | Lots, and storage locations for a per-location strategy |
| LIFO | Latest incoming date | Same |
| FEFO | Earliest removal date | Lots and expiration dates |
| Closest location | Location name, alphabetical | Storage locations and multi-step routes |
| Least packages | Package quantity closest to the demand | Packages |

FEFO dates, from the [FEFO page](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/removal_strategies/fefo.html) and [19.0 `product_expiry`](https://github.com/odoo/odoo/blob/19.0/addons/product_expiry/models/stock_move_line.py):

- Expiration date on a new lot = receipt date + product's `expiration_time` days, unless the lot already has one (GS1 AI 17 writes it directly).
- Removal date = expiration date − product's `removal_time` days. The FEFO page's example: expiration 30 days after receipt, removal 15 days before expiration, so a 1 January receipt expires 31 January and must be removed by 16 January.
- Best-before date and alert date are separate fields. They do not change reservation order.
- The removal strategy sorts by removal date, not by expiration date. A lot with no removal date sorts last (or not at all — do not invent a fallback; the product must have expiration dates enabled).

FIFO *removal* uses the quant's incoming date. FIFO *valuation* uses the incoming move's date. They coincide when each receipt is one lot and no one backdates a move. They diverge as soon as a lot is mixed or a move date is edited. Statera should store one `entered_at` and use it for both, or prove they are allowed to differ and show the difference on the move.

### 2.5 Batch, wave, cluster

All three are documented as picking methods. Community `stock_picking_batch` models the first two as one record (`stock.picking.batch`) with a boolean `is_wave` and two sequences (`picking.batch`, `picking.wave`).
Sources: [batch](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/picking_methods/batch.html), [wave](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/picking_methods/wave.html), [cluster](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/picking_methods/cluster.html), model in [19.0 `stock_picking_batch.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock_picking_batch/models/stock_picking_batch.py).

- **Batch.** Several transfers, picked in one walk, sorted into their delivery packages afterwards at the output location. Fits a small catalogue that is ordered often.
- **Wave.** A batch plus a split. Transfers are broken apart and regrouped by product location, category, or shipping deadline, then handed to different people. One sales order can be picked across several waves.
- **Cluster.** A batch where each order has its own bin, and the sort happens during the walk rather than after it. The documentation's own limits: urgent orders cannot jump the queue, and the batches are built by hand, so a bad grouping becomes a bottleneck.

20.0 Barcode, from the official release notes (the Barcode section was readable on the notes page): batches are *suggested* when several expected receipts share a vendor; backorders can be declined from the scanner; lots and serials can be generated in bulk; a package whose contents the vendor pre-encoded is received with one scan; a counted quantity can be typed; light users can be limited to the Barcode app.
Source: [Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes).

### 2.6 GS1-128 and DataMatrix grammar

Odoo does not implement "GS1" as a special parser beside the nomenclature. It implements a list of regular-expression rules on the barcode nomenclature, with `is_gs1_nomenclature` set. The scanner string is consumed left to right; the first matching rule at each offset wins; variable-length fields end at an FNC1 (`\x1D`, also accepted as the two characters the nomenclature's separator pattern allows) or at the end of the string. Parentheses in human-readable text are **not** part of the scanned data.
Sources: [GS1 nomenclature](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/barcode/operations/gs1_nomenclature.html), [GS1 usage](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/barcode/operations/gs1_usage.html). The same rules are the Community module `barcodes_gs1_nomenclature` (Debian publishes the 19.0 file; the behaviour below is the documentation's table, which matches that parser).

Default rules (pattern, then what Odoo writes):

| AI | Pattern (as documented) | Content | Odoo field |
| --- | --- | --- | --- |
| 00 | `(00)(\d{18})` | SSCC, fixed 18 digits, check digit | Package name |
| 01 | `(01)(\d{14})` | GTIN-14, check digit | Product barcode |
| 02 | `(02)(\d{14})` | GTIN of the items inside a logistic unit | Packaging |
| 10 | `(10)([!»%-/0-9:-?A-Z_a-z]{0,20})` | Lot, variable, up to 20, FNC1 if not last | Lot |
| 21 | `(21)([!»%-/0-9:-?A-Z_a-z]{0,20})` | Serial, same character class | Serial (stored as a lot with quantity 1) |
| 13 | `(13)(\d{6})` | Packaging date YYMMDD | Pack date |
| 15 | `(15)(\d{6})` | Best-before YYMMDD | Best before |
| 17 | `(17)(\d{6})` | Expiration YYMMDD | Expiry date |
| 30 | `(30)(\d{0,8})` | Variable count, integer | Quantity in units |
| 37 | `(37)(\d{0,8})` | Count of trade items inside AI 02 | Quantity |
| 310n | `(310[0-5])(\d{6})` | Net weight, kilograms | Quantity in kg |
| 311n | `(311[0-5])(\d{6})` | Length, metres | Quantity in m |
| 315n | `(315[0-5])(\d{6})` | Net volume, litres | Quantity in L |
| 316n | `(316[0-5])(\d{6})` | Net volume, cubic metres | Quantity in m³ |
| 321n | `(321[0-5])(\d{6})` | Length, inches | Quantity in inches |
| 357n | `(357[0-5])(\d{6})` | Net weight, ounces | Quantity in oz |
| 365n | `(365[0-5])(\d{6})` | Net volume, cubic feet | Quantity in ft³ |
| 91 | `(91)([!»%-/0-9:-?A-Z_a-z]{0,90})` | Company-internal packaging type | Package type |
| 410, 413, 414 | 13 digits | Ship-to GLN, ship-for GLN, physical location GLN | Destination, source, location |

Only AI 00, 01, and 02 require a check digit in Odoo's list.

The weight encoding the brief asked for, AI 310n: the last digit of the AI is the number of decimal places, and the payload is always 6 digits.

```
AI 3103, payload 001234   →   1.234 kg
AI 3100, payload 001234   →   1234 kg
```

In general `value = int(payload) / 10^n` for AI `310n`, `n ∈ 0..5`. The same rule applies to 311n, 315n, 316n, 321n, 357n, 365n. Odoo writes that number into the move's quantity, in the unit of measure named by the rule. A mismatch between the product's UoM and the AI's unit is a configuration error, not a conversion Odoo invents.

Dates are `YYMMDD`. This specification does not state a century window: the 19.0 documentation does not publish one, and inventing "00–49 means 2000" would be a fabricated rule.

A concrete receipt string from the usage documentation: 50 units of GTIN `20611628936004`, lot `LOT0002`, is scanned as `0120611628936004300000005010LOT0002` (AI 01, AI 30, AI 10). The GTIN on the product form is the 14 digits without the `01` prefix; shorter codes are left-padded with zeros.

Default (non-GS1) nomenclature is a different rule list: EAN-13 price (`23…..{NNNDD}`), discount (`22{NN}`), weight (`21…..{NNDDD}`), and internal prefixes for customer, cashier, location (`414` as a literal prefix, not GS1 AI 414), package (`PACK`), and lot (`10` as a literal prefix). Turning on GS1 nomenclature replaces this list. A warehouse that scans both internal location labels and GS1 case labels needs both, or location labels that are real GS1 AI 414 GLNs.
Source: [default nomenclature](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/barcode/operations/barcode_nomenclature.html).

---

## 3. Manufacturing

### 3.1 BoM types

`mrp.bom.type` has two values in Community 19.0 and 20.0: `normal` ("Manufacture this product") and `phantom` ("Kit"). There is no third type.
Source: [19.0 `mrp_bom.py`](https://github.com/odoo/odoo/blob/19.0/addons/mrp/models/mrp_bom.py), user-facing setup in [Bill of materials](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/basic_setup/bill_configuration.html).

**Normal.** Confirming a manufacturing order creates component moves into the Production location and a finished move out of it. Operations (`mrp.routing.workcenter`) name a work center, a duration (tracked, or manual), and an optional worksheet. A component line can name the operation that consumes it. Manufacturing readiness is either "all components available" or "components of the first operation available", in which case the order can start while later components are missing. Flexible consumption is `blocked`, `allowed`, or `allowed with warning`. `blocked` is the only mode a proof can accept without an explicit variance document.

**Phantom / kit.** No manufacturing order. At sale or delivery the BoM explodes into component moves. Kits cannot have a reordering rule (`check_kit_has_not_orderpoint` raises if one exists). Editing a phantom BoM that has already been used on a move is warned against: the public guidance is to archive the product and make a new BoM, because historical deliveries keep the old explosion only by accident.

Kit cost, from [19.0 `mrp_account` `stock_move.py` `_get_kit_price_unit`](https://github.com/odoo/odoo/blob/19.0/addons/mrp_account/models/stock_move.py): explode the BoM for the valuated quantity, take each component's valued unit cost from its stock moves (or the dropship unit cost if those moves are dropships), multiply by the exploded quantity, sum, and divide by the valuated kit quantity. The implementation also divides by `bom.product_qty`. That second division is easy to misread and is exactly the kind of scaling bug Statera should not copy. The specification of the *result* is: one kit's cost equals the sum of the costs of the components that left stock for that one kit. The theorem is `kit_cost_equals_exploded_component_cost` in §5.

**Multi-level explosion.** A normal component that itself has a normal BoM becomes a child manufacturing order (or a purchase, if the route says so) via the pull rules. A phantom component is expanded in place, and the expansion is recursive: `preload_phantom_boms` loads the whole phantom closure before the walk. A phantom that contains a normal BoM stops at that normal BoM; it does not silently manufacture.

**Cycles.** `_check_bom_cycle` walks components through their BoMs and raises if a component is already in the finished-product set of the walk: "The current configuration is incorrect because it would create a cycle between these products." The check is per variant when lines apply to variants. It is a validation error at write time, not a depth limit at explosion time. A cycle introduced through a phantom that the check's BoM finder does not see (archived BoM, wrong company, kit used only on a sale route) still explodes until the stack overflows. Statera should treat the BoM graph as a static DAG and refuse to commit an edge that closes a cycle, including through phantoms. See §5.

**By-products.** Enabled separately. A by-product line has a product (must differ from the BoM's product), a quantity, an optional operation, and a `cost_share` percentage. The sum of cost shares on a variant is constrained to `≤ 100`. Shares must be `≥ 0`.
Source: [BoM by-products](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/basic_setup/bill_configuration.html), constraint in [19.0 `mrp_bom.py`](https://github.com/odoo/odoo/blob/19.0/addons/mrp/models/mrp_bom.py).

**Scrap.** A scrap is an ordinary stock move from the component location (or the finished location) to the scrap location, which is an Inventory Loss location. It is valued like any other issue. There is no separate "scrap value" field. If the loss location has an account, perpetual valuation posts it; otherwise it waits for the closing entry (§1.7).

### 3.2 Work centers, routing, OEE

A work center has a resource calendar, a time efficiency (percent, default 100), an OEE target (default 90), and productivity logs with a `loss_type`. Community computes two ratios over a rolling one-month window. Source: [19.0 `mrp_workcenter.py`](https://github.com/odoo/odoo/blob/19.0/addons/mrp/models/mrp_workcenter.py).

```
OEE_odoo        = 100 · productive_time / (productive_time + blocked_time)
performance_odoo = 100 · Σ duration_expected / Σ duration          # done work orders only
```

`productive_time` sums logs whose `loss_type` is `productive`. Everything else with an end date, including `performance` losses, counts as blocked. If there is no productive time, OEE is 0. This is **not** the ISO textbook OEE of availability × performance × quality. Quality is absent. Performance is a second field, not a factor inside `oee`. A Statera proof that copies the name "OEE" must either compute this ratio and label it `odoo_oee`, or compute the three-factor form and not claim it matches Odoo. Mixing them is how a shop-floor dashboard lies.

Duration of an operation is either the manual default or a rolling estimate from the last work orders ("compute based on tracked time"). Work-order dependencies (a later operation waits for an earlier one) are a separate configuration; the 20.0 release adds continuous production on top.

**Odoo 20.0 manufacturing, from the Community tree and the release notes.** `mrp.bom.continuous` is read by the production model: when it is set, registering a produced quantity on a work order releases the next operation for that quantity instead of waiting for the whole order. Manufacturing orders can be split (`action_split`, quantities must stay within the remaining demand) and are planned as soon as possible unless a date is set. The release notes add, as Enterprise shop-floor surface (not re-derived from a Community file in this pass): a weekly MO kanban, work-order Gantt with drag and drop, a per-employee view, a barcode on the work center, and HTML notes on the shop-floor instruction. Source for `continuous` and split: [20.0 `mrp_production.py`](https://github.com/odoo/odoo/blob/20.0/addons/mrp/models/mrp_production.py). Source for the shop-floor list: [Odoo 20 release notes](https://www.odoo.com/odoo-20-release-notes).

### 3.3 Cost roll-up, including the by-product leak

When a manufacturing order posts inventory, `_cal_price` sets `price_unit` on the unfinished finished-goods moves and on the by-product moves. Source: [19.0 `mrp_account` `mrp_production.py`](https://github.com/odoo/odoo/blob/19.0/addons/mrp_account/models/mrp_production.py), and the 20.0 copy of the same function which differs by one `abs`.

Let `Q` be the sum of the main product's unfinished finished-move quantities, in the product UoM. Let `C_comp` be the sum of the consumed component moves' values (20.0 takes the absolute value, because those values are now negative). Let `C_wc` be the sum of `workorder._cal_cost()`. Let `C_extra = extra_cost · Q`, where `extra_cost` is a per-unit manual addition copied onto backorders.

```
Total = C_comp + C_wc + C_extra
S     = Σ byproduct.cost_share          # percentages, zeros included, sum ≤ 100
```

For each by-product move that is not done or cancelled:

- If its costing method is FIFO or AVCO and its share is not zero: `price_unit = Total · share / 100 / byproduct_qty`.
- Otherwise (standard cost, or a zero share): `price_unit = standard_price`. The share is still added into `S`.

For the main product:

- Standard cost: `price_unit = standard_price`. Component cost does **not** flow into the standard price through this function.
- FIFO or AVCO: `price_unit = Total · round(1 − S/100, 0.0001) / Q`.

The finished move's stock value is then `quantity · price_unit` via `_get_value_from_production`.

The leak: a **standard-cost by-product with a non-zero cost share** reduces the main product's unit cost (through `S`) and does not receive that value itself (it keeps `standard_price`). The share leaves the system. A zero-share by-product correctly adds nothing and takes nothing. A FIFO by-product with a share correctly receives `Total · share / 100`. The theorem `byproduct_shares_conserve_total` in §5 forbids the standard-cost hole: either the by-product's inventory value increases by its share, or the share is zero.

Rounding: `1 − S/100` is rounded to 0.0001 before it multiplies `Total`. Shares that sum to 100 can still leave a residual of `Total · 0.00005` on the floor. Integer minor units with the largest-remainder method remove it (§6).

### 3.4 Subcontracting

Public documentation splits two commercial shapes. [Basic subcontracting](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/subcontracting/subcontracting_basic.html): the subcontractor buys the components and sells a finished good. That is an ordinary purchase. The receipt is valued by §1.3 (bill, else purchase price). No component stock leaves the company.

The Community module `mrp_subcontracting` is the other shape: the company owns the components, ships them to a subcontractor location, and receives the finished good back. Confirming the receipt creates a manufacturing order of the subcontracted BoM at that location. Component moves either consume stock already at the subcontractor or pull a resupply transfer from the company's warehouse. The finished receipt is a production receipt, so its value is the roll-up of §3.3 (components consumed at the subcontractor, plus the subcontracting service, which arrives as the purchase price / `extra_cost` depending on how the BoM is priced) rather than the purchase price alone.

The cost leak practitioners hit: components shipped to the subcontractor are valued out of the company's internal location, and if the subcontract MO is cancelled, returned short, or finished for a different quantity than the components sent, the component value sits at the subcontractor location with no finished good absorbing it. Odoo does not have a proof that "components sent" equals "components consumed plus components returned plus components still at the subcontractor". Statera should. That is `subcontract_component_conservation` in §5.

20.0 release notes, as reported by implementers reading them: the subcontracting MO overview shows the quantity sitting at the subcontractor. That is a view on the same location, not a new valuation rule. Not re-derived from an Enterprise file.

### 3.5 MPS

[Master production schedule](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/workflows/use_mps.html): a per-product, per-period grid. The user types a demand forecast. Suggested replenishment is forecast demand plus the desired safety stock, minus on-hand, minus supply already planned. The user then creates the purchase or the manufacturing order; the MPS does not have to create it (automatic replenishment is optional, and the documentation warns that leaving reordering rules on for an MPS product double-counts demand).

A real 19.0 bug, with the mechanism written out by the reporter: MPS sets `date_planned` to the first instant of the forecast period. `stock.rule._get_date_planned` subtracts `bom.produce_delay` days, and if that subtraction changes nothing (delay is 0) it subtracts one hour anyway. A 1 March 00:00 plan becomes 28 February 23:00, so the MO lands in the previous month. The `skip_lead_time` context the MPS passes is not read.
Source: [odoo/odoo#253142](https://github.com/odoo/odoo/issues/253142). Statera should schedule at the period start the planner asked for. Lead time is a separate, explicit subtraction, and a zero lead time subtracts zero.

### 3.6 PLM and engineering change orders

PLM is Enterprise. This section uses the public documentation only. [Engineering change orders](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/plm/manage_changes/engineering_change_orders.html): an ECO is a document that proposes a new version of a product or a BoM, moves through stages (the stage is configurable, and stages can gate a new product introduction versus a regulatory change), and on approval applies the new BoM version. The BoM form's Version field is what PLM writes. The public BoM model itself has no version table in Community; versioning is the ECO's job. Applying an ECO should archive or supersede the previous BoM, not edit it in place — the same warning Community already gives for a phantom that has been used.

20.0 PLM, from release-note summaries (Enterprise, not read as source): BoM comparison between versions, an optional version bump (an ECO can apply without forcing a new version number), and product updates. Treat those three as release-note claims, not as algorithms. The invariant Statera wants does not depend on them: a BoM version is immutable once a manufacturing order has referenced it, and a new version is a new row. See `bom_version_immutable_once_used` in §5.

---

## 4. Quality and maintenance

Both apps are Enterprise. No Enterprise source was read. The behaviour below is the 19.0 user documentation, plus two 20.0 release-note items.

### 4.1 Quality control points

A quality control point creates quality checks when an operation happens. [Control points](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_management/quality_control_points.html). It names:

- a title, one or more products (or a category), and an operation type (receipt, delivery, manufacturing, or a specific work-order operation);
- a control frequency: **All** (every time the operation matches), **Randomly** (a configured percent of operations), or **Periodically** (once per N days, weeks, or months);
- a type, one of: Instructions, Take a Picture, Register Production (confirm the quantity produced), Pass-Fail, Measure, Worksheet, Print Label;
- a team and a responsible user;
- a failure message, shown when the check fails, which can tell the operator to open a quality alert;
- notes, which the operator does not see.

[Pass-Fail](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_check_types/pass_fail_check.html) stores a criterion as text and a boolean outcome. [Measure](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_check_types/measure_check.html) stores a norm and a tolerance. The operator types a number. If a norm is set, the check passes exactly when the measurement lies inside the tolerance, and fails otherwise. A failure dialog offers "correct the measurement" or "confirm the failure". The documented warning quotes the measured value and the allowed interval.

A check that is not tied to a QCP can be created by hand, for one operation or one product. Alerts are a separate document: they can be opened from a manufacturing order, a transfer, or a work order, and only after a check has been requested for that document (the button is hidden otherwise).
Source: [quality alerts](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_management/quality_alerts.html).

**Quarantine.** The 19.0 pages describe a failure as an alert plus the failure message. They do not describe an automatic stock move into a quarantine location. A 3-step receipt's Quality location (§2.1) is a holding location in the route, not a destination chosen by a failed check. The 20.0 release notes add a Quality item named "Failure location" (and "Bypass quality checks"), reported by the notes index and by implementers. Until that item is read as a behaviour, Statera should model quarantine as an explicit, valued move to an internal location with `usage` still `internal` but a `quality_hold` flag that blocks reservation. A failed check proposes that move. It does not post it by itself. Passing a later check proposes the move back to stock. Both moves conserve quantity and, if the product is valued, conserve value.

20.0 also, from the same release-note index: an administrator can bypass a check that would otherwise block validation of the delivery. A bypass is a documented exception with a user, or it is a hole. The theorem `quality_hold_blocks_delivery` allows a bypass only when a named principal with that right records one.

Work-order instructions on a BoM are QCPs of type Instructions. The Quality app has to be installed or the BoM's instruction column has nothing to open. That coupling is real and is a reason to keep quality checks as data on the operation, not as a separate product.

### 4.2 Maintenance

[Maintenance requests](https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/maintenance/maintenance_requests.html): a request is either **preventive** (scheduled, to avoid a breakdown) or **corrective** (something broke). It targets an equipment record or a work center. Creating a request requires either full Maintenance access or being a follower of that equipment. Stages track the request. A preventive request that is not done by its date is overdue; the documentation does not say it blocks the work center by itself. Blocking a work center is a separate action (`button_block`), and a blocked center's productivity log is what drives the OEE ratio in §3.2.

20.0 release notes list three Maintenance items: Gantt views on requests, teams on stages, and UX changes. No valuation impact. A preventive plan that consumes spare parts should consume them as a normal issue (a move to a maintenance location or straight to Inventory Loss), valued by §1.4, not as a silent quantity edit.

---

## 5. Failure modes, and the theorems that close them

Each row is a public report or a behaviour read in the Community tree, then the Lean statement that makes it unrepresentable. Theorems already in `proof/Inventory.lean` are named so they are extended, not rewritten. None of these are proved by this document.

| # | Failure | What was verified | Theorem |
| --- | --- | --- | --- |
| 1 | Inventory report ≠ stock-account balance | Designed gap in 19 (cheat sheet). Made worse by landed costs that update `move.value` and post no journal item: [odoo/odoo#249198](https://github.com/odoo/odoo/issues/249198). | `stock_value_equals_stock_account` — after every committed command, the sum of valued on-hand layers equals the sum of stock-account journal lines, in minor units. |
| 2 | AVCO blows up or goes silent when on-hand is negative | 19/20 reset in `_run_avco`: if `q ≤ 0` before a receipt, `c' = v_in / q_in` and the old value is dropped (§1.4). Older cousin with a negative value after a late bill: [odoo/odoo#187169](https://github.com/odoo/odoo/issues/187169) (16.0, the same shape). 19.0 reports of bill-driven AVCO that cannot be explained from the moves: [odoo/odoo#229627](https://github.com/odoo/odoo/issues/229627), [odoo/odoo#246684](https://github.com/odoo/odoo/issues/246684) (titles; bodies are thin or empty). | `negative_on_hand_unrepresentable` — extends `negative_stock_prevented`. No state has `q < 0`. The reset branch is dead code. `avco_average_is_weighted` — if `q > 0` and `q' > 0`, then `c' = (q·c + v_in) / q'` exactly, in rationals. |
| 3 | FIFO division by a zero remaining quantity | Historical [odoo/odoo#29944](https://github.com/odoo/odoo/issues/29944): `remaining_value / remaining_qty` when the candidate's remaining quantity is zero. The 19/20 stack walk divides by `valued_qty` and by `in_qty` in the same family of places. | `fifo_consume_never_divides_by_zero` — a layer enters the stack only with `remaining_qty > 0`, and `take_value = value · take / qty` is stated on integers with `qty > 0`. |
| 4 | Already-sold FIFO layer swallows a landed cost | §1.6: the journal item uses `remaining_qty`. When that is 0, freight never reaches COGS and may still change the inventory report. [odoo/odoo#249198](https://github.com/odoo/odoo/issues/249198). | `landed_cost_splits_exactly` — the rounded shares sum to the freight, in minor units. `landed_cost_follows_the_units` — of a layer's added cost, `remaining_qty/qty` stays on the layer and the rest is posted to the issues that consumed it, in the order they consumed it. Nothing is dropped. |
| 5 | Circular BoM | `_check_bom_cycle` raises when the walk re-enters a finished product. The check is only as good as the BoM finder (company, active flag, phantom closure). | `bom_graph_is_acyclic` — the directed graph of (normal and phantom) edges has no cycle. Commit of an edge that closes one is rejected. Explosion is then well-founded, so `bom_explosion_terminates`. |
| 6 | Double reservation | `available = quantity − reserved_quantity` with no SQL bound, and a repair pass that redistributes a negative available. Two concurrent assigns both observe the same available. [19.0 `stock_quant.py`](https://github.com/odoo/odoo/blob/19.0/addons/stock/models/stock_quant.py). | `reservation_bounded` — `0 ≤ reserved ≤ on_hand` is an invariant of every quant, proved from the single-writer transaction, not from a later repair. `reservation_matches_move_lines` — the sum of reserved quantities on move lines in state assigned equals `reserved` on the quant. |
| 7 | Subcontracting cost left at the subcontractor | §3.4. Components leave internal stock; a cancelled or short MO does not bring their value back and does not put it on a finished good. | `subcontract_component_conservation` — for each subcontract order, components shipped = components consumed + components returned + components still at the subcontractor location, in quantity and in value. |
| 8 | By-product cost share destroys value | §3.3. A standard-cost by-product still counts in `S`, which reduces the finished good, and then keeps its own standard price. The share vanishes. | `byproduct_shares_conserve_total` — `Q · finished_unit + Σ (byproduct_qty · byproduct_unit) = Total`, exactly. A standard-cost by-product is only legal with share 0, or its standard price is adjusted by the same command that posts the finished good. |
| 9 | Multi-lot component valued at the wrong lot's cost | Open report [odoo/odoo#267196](https://github.com/odoo/odoo/issues/267196): FIFO plus valuation-by-lot, one component consumed from several lots, finished-good cost wrong. Consistent with the lot split in §1.4, which proportions a move's value by quantity when the lots on one move disagree. | `lot_value_is_not_pooled` — a consumption of lot L is valued at L's own stack, never at the product's pooled average, when lot valuation is on. The finished good's component cost is the sum of those lot costs. |
| 10 | MPS plans into the previous month | [odoo/odoo#253142](https://github.com/odoo/odoo/issues/253142). Zero `produce_delay` still subtracts one hour, and the skip-lead-time flag is ignored. | `mps_date_is_the_period_start` — with lead time 0, the planned date equals the period start the planner stored. `lead_time_subtracts_only_the_lead_time`. |
| 11 | Purchase discount valued at the gross price | [odoo/odoo#241573](https://github.com/odoo/odoo/issues/241573). Bill is net, stock is gross, for FIFO and AVCO. | `acquisition_cost_is_the_net_bill` — the value priority in §1.3 uses the posted bill's net (after discount, before recoverable tax). A commercial discount never creates a stock-versus-bill gap. |
| 12 | Multi-company valuation reads another company's standard price | [odoo/odoo#249985](https://github.com/odoo/odoo/issues/249985), closed as fixed in 19.0 (`701729d`) after a reopen. The bug existed; the fix is upstream. | `valuation_is_company_local` — extends `cross_company_stock_rejected`. Cost, layers, and the stock account of company A are invisible to a command running as company B. |
| 13 | FIFO valuation report recurses | [odoo/odoo#239564](https://github.com/odoo/odoo/issues/239564). Title only in the public thread. Plausible from the stack builder, which searches moves to explain `qty_available` while computing a value that itself reads `qty_available`. | `valuation_is_structural` — value is a fold over an explicit layer table, not a recursive computed field. The fold is terminating because the layer list is finite and ordered. |
| 14 | Inconsistent FIFO product valuation | [odoo/odoo#231659](https://github.com/odoo/odoo/issues/231659). Title only, labelled Logistics. Not enough to state a mechanism. Listed so it is not forgotten; no theorem is hung on an empty body. | — |

Two further theorems fall out of the sign change and the removal/cost split, and they are worth proving even though they are not "bugs" in the tracker:

- `outgoing_value_sign_is_explicit` — an issue stores a direction and a non-negative cost. It does not store a negative amount that a later `abs` has to undo. This deletes the 19-versus-20 footgun in §1.7 and §3.3.
- `removal_does_not_change_cost` — permuting which lot is reserved (FEFO versus FIFO versus LIFO) does not change `Σ layer value` and does not change the journal entry. It only changes the lot identifiers on the move lines.

Suggested module split, next to the existing `proof/Inventory.lean`:

- `proof/Valuation.lean` — theorems 1, 2, 3, 4, 11, 12, 13, plus the two sign/removal theorems.
- `proof/Mrp.lean` — theorems 5, 7, 8, 9, 10.
- `proof/Reservation.lean` — theorem 6, plus `quality_hold_blocks_delivery` from §4.1.

`proof/Inventory.lean` stays the quantity conservation layer. Valuation imports it. A valued move that fails quantity conservation is rejected before any cost arithmetic runs.

---

## 6. Slice S5 data structures and the SQLite schema

The store today (`crates/statera-store/src/db.rs`) has `stock_quants(company, product, location, qty INTEGER CHECK qty ≥ 0)` and `stock_moves` with a positive integer quantity and a state. Journal lines are already minor units (`debit_minor`, `credit_minor`, exactly one of them zero). S5 extends that. It does not add a parallel valuation database, and it does not add floats.

### 6.1 Money and quantity

- Money is `INTEGER` minor units of the company currency. A split that must sum to `A` uses the largest-remainder method: each line gets `floor(A · weight / W)`, and the leftover minor units go one each to the lines with the largest remainders, breaking ties by line id. This replaces Odoo's "dump the rounding residual on `max(id)`", which is deterministic but not stable under line insertion, and it replaces half-up float rounding.
- Quantity is `INTEGER` in the product's base unit (the smallest unit the product is counted in). A UoM conversion that is not an integer ratio is a data error at product setup, not a silent float. Odoo's UoM float rounding is the root of several of the division bugs above.
- A unit cost is not stored as a float. Where a display cost is needed it is `value_minor` and `qty` kept side by side, and the quotient is computed in rationals at the edge.

### 6.2 Tables

Existing `stock_quants` gains reservation and lot identity. The primary key grows. A migration adds columns; it does not recreate the table under a new name.

```sql
-- extended quant. qty and reserved stay non-negative, reserved never exceeds qty.
-- quality_hold = 1 blocks reservation (theorem quality_hold_blocks_delivery).
ALTER TABLE stock_quants ADD COLUMN lot_id INTEGER NOT NULL DEFAULT 0;
ALTER TABLE stock_quants ADD COLUMN reserved_qty INTEGER NOT NULL DEFAULT 0
    CHECK (reserved_qty >= 0);
-- SQLite cannot add a cross-column CHECK with ALTER in older versions.
-- The new table, created in the same migration, is:
CREATE TABLE stock_quants_s5 (
    company_id    INTEGER NOT NULL,
    product_id    INTEGER NOT NULL,
    location_id   INTEGER NOT NULL,
    lot_id        INTEGER NOT NULL DEFAULT 0,
    qty           INTEGER NOT NULL CHECK (qty >= 0),
    reserved_qty  INTEGER NOT NULL DEFAULT 0 CHECK (reserved_qty >= 0),
    quality_hold  INTEGER NOT NULL DEFAULT 0 CHECK (quality_hold IN (0, 1)),
    entered_at    TEXT NOT NULL,          -- ISO-8601, one clock for FIFO removal and FIFO cost
    PRIMARY KEY (company_id, product_id, location_id, lot_id),
    CHECK (reserved_qty <= qty)
);

CREATE TABLE stock_lots (
    id              INTEGER PRIMARY KEY,
    company_id      INTEGER NOT NULL,
    product_id      INTEGER NOT NULL,
    name            TEXT NOT NULL,
    expiration_at   TEXT,                 -- NULL if the product has no expiry
    removal_at      TEXT,                 -- FEFO key; NULL sorts after every dated lot
    UNIQUE (company_id, product_id, name)
);

-- One row per incoming valued slice that still has quantity, plus the issues
-- that consumed it. direction is 'in' or 'out'. value_minor is always >= 0.
-- outgoing_value_sign_is_explicit: no negative amounts.
CREATE TABLE valuation_layers (
    id              INTEGER PRIMARY KEY,
    company_id      INTEGER NOT NULL,
    product_id      INTEGER NOT NULL,
    lot_id          INTEGER NOT NULL DEFAULT 0,
    move_id         INTEGER NOT NULL REFERENCES stock_moves(id),
    direction       TEXT NOT NULL CHECK (direction IN ('in', 'out')),
    qty             INTEGER NOT NULL CHECK (qty > 0),
    value_minor     INTEGER NOT NULL CHECK (value_minor >= 0),
    remaining_qty   INTEGER NOT NULL CHECK (remaining_qty >= 0),
    method          TEXT NOT NULL CHECK (method IN ('standard', 'average', 'fifo')),
    posted_move_id  INTEGER REFERENCES journal_moves(id),
    CHECK (remaining_qty <= qty),
    CHECK (direction = 'in' OR remaining_qty = 0)
);

CREATE INDEX valuation_layers_fifo
    ON valuation_layers (company_id, product_id, lot_id, direction, id)
    WHERE remaining_qty > 0;

-- Manual edits and bill-driven revalues. Append-only. The layer is updated
-- in the same transaction, and a journal line is posted in that same transaction
-- (theorem 1). This replaces product.value and the closing entry.
CREATE TABLE valuation_adjustments (
    id               INTEGER PRIMARY KEY,
    layer_id         INTEGER NOT NULL REFERENCES valuation_layers(id),
    delta_value_minor INTEGER NOT NULL,   -- signed; the layer's value_minor stays >= 0
    reason           TEXT NOT NULL CHECK (reason IN (
                         'bill', 'landed', 'manual', 'production', 'standard_change')),
    source_id        TEXT NOT NULL,       -- idempotency key of the command
    created_at       TEXT NOT NULL
);

CREATE TABLE landed_cost_lines (
    id            INTEGER PRIMARY KEY,
    company_id    INTEGER NOT NULL,
    amount_minor  INTEGER NOT NULL CHECK (amount_minor >= 0),
    method        TEXT NOT NULL CHECK (method IN (
                      'equal', 'quantity', 'current_cost', 'weight', 'volume')),
    UNIQUE (company_id, id)
);

CREATE TABLE landed_cost_shares (
    line_id        INTEGER NOT NULL REFERENCES landed_cost_lines(id),
    layer_id       INTEGER NOT NULL REFERENCES valuation_layers(id),
    share_minor    INTEGER NOT NULL CHECK (share_minor >= 0),
    PRIMARY KEY (line_id, layer_id)
);
-- Trigger or the posting command checks Σ share_minor = amount_minor.

CREATE TABLE boms (
    id            INTEGER PRIMARY KEY,
    company_id    INTEGER NOT NULL,
    product_id    INTEGER NOT NULL,
    version       INTEGER NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('normal', 'phantom')),
    qty           INTEGER NOT NULL CHECK (qty > 0),
    active        INTEGER NOT NULL CHECK (active IN (0, 1)),
    UNIQUE (company_id, product_id, version)
);

CREATE TABLE bom_lines (
    bom_id        INTEGER NOT NULL REFERENCES boms(id),
    component_id  INTEGER NOT NULL,
    qty           INTEGER NOT NULL CHECK (qty > 0),
    PRIMARY KEY (bom_id, component_id)
);

CREATE TABLE bom_byproducts (
    bom_id        INTEGER NOT NULL REFERENCES boms(id),
    product_id    INTEGER NOT NULL,
    qty           INTEGER NOT NULL CHECK (qty > 0),
    share_bps     INTEGER NOT NULL CHECK (share_bps >= 0 AND share_bps <= 10000),
    PRIMARY KEY (bom_id, product_id)
);
-- share_bps is basis points. Σ share_bps <= 10000, checked by the command
-- because SQLite has no easy multi-row CHECK. Theorem 8 then holds in integers:
-- finished_value = Total * (10000 - Σ share_bps) / 10000, remainder to the
-- finished good.

CREATE TABLE quality_checks (
    id            INTEGER PRIMARY KEY,
    company_id    INTEGER NOT NULL,
    product_id    INTEGER NOT NULL,
    move_id       INTEGER REFERENCES stock_moves(id),
    kind          TEXT NOT NULL CHECK (kind IN ('pass_fail', 'measure', 'instruction')),
    norm_ppm      INTEGER,               -- measure only, parts-per-million of the unit
    tol_ppm       INTEGER,
    measured_ppm  INTEGER,
    outcome       TEXT NOT NULL CHECK (outcome IN ('pending', 'pass', 'fail', 'bypass')),
    bypass_user   TEXT,
    CHECK (outcome != 'bypass' OR bypass_user IS NOT NULL),
    CHECK (kind != 'measure' OR (norm_ppm IS NOT NULL AND tol_ppm IS NOT NULL))
);
```

`bom_lines` is the edge list `bom_graph_is_acyclic` checks inside the same transaction as the insert. A recursive CTE with a depth cap is the runtime guard; the Lean proof is that the cap is never hit because the graph was acyclic at every commit.

### 6.3 How the three methods sit on these tables

- **Standard.** No open layers are required for the arithmetic. `v = q · c` with `c` a minor-unit cost on the product (or the lot). A change of `c` writes one journal entry for `q · (c' − c)` and one `valuation_adjustments` row. Issues write an `out` layer with `value_minor = q_out · c` so COGS is a row, not a recomputation.
- **AVCO.** The product (or lot) stores `on_hand_qty` and `on_hand_value_minor`. A receipt with `on_hand_qty > 0` sets `value' = value + v_in`, `c' = value' / qty'` in rationals, and the next issue uses that pair. The theorem `avco_average_is_weighted` is this update. Because `on_hand_qty = 0` is the only non-positive state, a receipt onto zero starts a fresh pair `(q_in, v_in)` with nothing to discard.
- **FIFO.** Each receipt inserts an `in` layer with `remaining_qty = qty`. An issue walks `valuation_layers_fifo` by `id` (insertion order is the receipt order, under the single writer) and decrements `remaining_qty`. `take_value` is integer: `value_minor · take / qty`, with the remainder minor unit staying on the layer that had the largest remainder. `SUM(remaining value)` over open `in` layers is the on-hand value, and it equals the stock account.

Landed cost inserts `landed_cost_shares` and then applies theorem 4: the open portion stays on the layer, the consumed portion posts to the `out` layers that took it, and a journal line is written for both. There is no "remaining quantity is zero, so post nothing" branch.

### 6.4 What S5 deliberately does not copy

- `stock.valuation.layer` as a name, or as a table that stores both signs in one float `value`.
- A closing entry that is allowed to be the first moment the balance sheet matches the warehouse.
- Float `reserved_quantity`, and a repair pass that runs after the invariant has already been broken.
- The one-hour MPS fudge, and `abs` around component values.
- Textbook OEE under Odoo's field name. If the shop floor wants Odoo's ratio, store `productive_seconds` and `blocked_seconds` and compute `100 · productive / (productive + blocked)` over a declared window. Call the field `odoo_oee`.
- Perpetual-versus-periodic as two posting engines. Statera posts on the move. Periodic accounting, if a company wants the European presentation, is a reporting reclassification of those same entries (expense by nature versus COGS), not a second writer.

---

## 7. Source list

Counted once each. Official documentation and the release notes are public. GitHub `odoo/odoo` paths are the public LGPL-3 Community tree at the named branch. Issues are public tracker threads. The forum thread is public. No Enterprise repository appears.

**Official documentation and release notes (26).**

1. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/cheat_sheet.html>
2. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/inventory_valuation/landed_costs.html>
3. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/barcode/operations/gs1_nomenclature.html>
4. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/barcode/operations/gs1_usage.html>
5. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/barcode/operations/barcode_nomenclature.html>
6. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations.html>
7. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations/receipts_delivery_two_steps.html>
8. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations/use_routes.html>
9. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/daily_operations/putaway.html>
10. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/removal_strategies.html>
11. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/removal_strategies/fefo.html>
12. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/removal_strategies/fifo.html>
13. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/picking_methods/batch.html>
14. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/picking_methods/wave.html>
15. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/shipping_receiving/picking_methods/cluster.html>
16. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/inventory/warehouses_storage/inventory_management/use_locations.html>
17. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/basic_setup/bill_configuration.html>
18. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/subcontracting/subcontracting_basic.html>
19. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/manufacturing/workflows/use_mps.html>
20. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/plm/manage_changes/engineering_change_orders.html>
21. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_management/quality_control_points.html>
22. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_check_types/measure_check.html>
23. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_management/quality_alerts.html>
24. <https://www.odoo.com/odoo-20-release-notes>
25. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/quality/quality_check_types/pass_fail_check.html>
26. <https://www.odoo.com/documentation/19.0/applications/inventory_and_mrp/maintenance/maintenance_requests.html>

**Public Community source (21 files, branch pinned in the link).**

27. <https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/product.py>
28. <https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/product.py>
29. <https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/product_value.py>
30. <https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/product_value.py>
31. <https://github.com/odoo/odoo/blob/19.0/addons/stock_account/models/stock_move.py>
32. <https://github.com/odoo/odoo/blob/20.0/addons/stock_account/models/stock_move.py>
33. <https://github.com/odoo/odoo/blob/19.0/addons/stock_landed_costs/models/stock_landed_cost.py>
34. <https://github.com/odoo/odoo/blob/20.0/addons/stock_landed_costs/models/stock_landed_cost.py>
35. <https://github.com/odoo/odoo/blob/19.0/addons/stock/models/stock_location.py>
36. <https://github.com/odoo/odoo/blob/19.0/addons/stock/models/stock_quant.py>
37. <https://github.com/odoo/odoo/blob/19.0/addons/mrp/models/mrp_bom.py>
38. <https://github.com/odoo/odoo/blob/19.0/addons/mrp/models/mrp_workcenter.py>
39. <https://github.com/odoo/odoo/blob/19.0/addons/mrp_account/models/mrp_production.py>
40. <https://github.com/odoo/odoo/blob/20.0/addons/mrp_account/models/mrp_production.py>
41. <https://github.com/odoo/odoo/blob/19.0/addons/mrp_account/models/stock_move.py>
42. <https://github.com/odoo/odoo/blob/19.0/addons/purchase_stock/models/account_invoice.py>
43. <https://github.com/odoo/odoo/blob/19.0/addons/purchase_stock/models/stock_move.py>
44. <https://github.com/odoo/odoo/blob/19.0/addons/purchase_stock/models/account_move_line.py>
45. <https://github.com/odoo/odoo/blob/19.0/addons/product_expiry/models/stock_move_line.py>
46. <https://github.com/odoo/odoo/blob/19.0/addons/stock_picking_batch/models/stock_picking_batch.py>
47. <https://github.com/odoo/odoo/blob/20.0/addons/mrp/models/mrp_production.py>

**Public issues and one forum thread (12).**

48. <https://github.com/odoo/odoo/issues/249198>
49. <https://github.com/odoo/odoo/issues/241573>
50. <https://github.com/odoo/odoo/issues/229627>
51. <https://github.com/odoo/odoo/issues/246684>
52. <https://github.com/odoo/odoo/issues/239564>
53. <https://github.com/odoo/odoo/issues/231659>
54. <https://github.com/odoo/odoo/issues/267196>
55. <https://github.com/odoo/odoo/issues/253142>
56. <https://github.com/odoo/odoo/issues/249985>
57. <https://github.com/odoo/odoo/issues/187169>
58. <https://github.com/odoo/odoo/issues/29944>
59. <https://www.odoo.com/forum/help-1/odoo-19-ee-how-to-set-up-per-supplier-cbm-volume-for-landed-cost-by-volume-split-when-same-sku-comes-from-multiple-vendors-with-different-box-sizes-298976>

**Verified URL count: 59.** Of these, 26 are official documentation pages (including the 20.0 release notes), 21 are public Community source files, 11 are public GitHub issues, and 1 is a public forum thread. Items 48, 50, 51, 52, and 53 have empty or near-empty public bodies; their titles are cited as leads and the mechanisms in the text come from the source files, not from those threads.
