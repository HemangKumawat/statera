# Pons — Odoo 19/20 Community ORM, views, and the static transpiler

Clean-room specification for `statera pons inspect` and the funded conversion factory.
Primary sources only: Odoo 19.0 and 20.0 Community (`LGPL-3`, public `github.com/odoo/odoo`), official developer docs, and one public core pull request. No OEL-1.0 / OPL-1 source was opened. Nothing in this file is a license to copy Community Python into the `MIT OR Apache-2.0` Statera tree.

Corpus pin for every count below: `odoo/odoo` branch `20.0` at `0a8eb4c7db0585570ed98743433d53fd8bbd45a7` (2026-12-07, `[FIX] tools: handle non-printing unicode characters`). Odoo 18.0 and 19.0 facts were read from the same public repository at the branch tips fetched the same day, file by file, not from this commit.

Measured this session, not taken from `docs/OMARCHY-AND-PLUGIN-ROADMAP.md`.

## 0. Corrections that change the design

These are load-bearing. The rest of the spec follows them.

1. **Polish domains are old. The `Domain` class is the 19 addition.** `odoo/osv/expression.py` on 18.0 has `AND` / `OR` helpers and no `class Domain` (64,712 bytes, fetched 2026-12-07). `class Domain` lives in `odoo/orm/domains.py` on 19.0 (2,049 lines) and 20.0 (2,182 lines). The list form `['&', ('state', '=', 'posted'), …]` is the legacy prefix notation that `Domain()` parses. [domains.py module comment](https://github.com/odoo/odoo/blob/19.0/odoo/orm/domains.py), [18.0 expression.py](https://github.com/odoo/odoo/blob/18.0/odoo/osv/expression.py).

2. **`models.Constraint` / `Index` / `UniqueIndex` arrive in 19, and 20 keeps them.** On 18.0, `_sql_constraints` is a real list that `_add_sql_constraints` installs ([`odoo/models.py`](https://github.com/odoo/odoo/blob/18.0/odoo/models.py)). On 19 and 20, `add_to_registry` logs `Model attribute '_sql_constraints' is no longer supported, please define models.Constraint on the model.` and does not translate the list ([`model_classes.py`](https://github.com/odoo/odoo/blob/19.0/odoo/orm/model_classes.py)). The method still named `_add_sql_constraints` on 20.0 walks `self._table_objects`, not the old attribute ([`models.py` around the schema init](https://github.com/odoo/odoo/blob/20.0/odoo/orm/models.py)). Public introduction: [odoo/odoo#175783](https://github.com/odoo/odoo/pull/175783). In the pinned 20.0 addons tree, `models.Constraint` appears in 203 Python files, `models.Index(` in 38, `models.UniqueIndex` in 32, and the only addon hit for the string `_sql_constraints` is a comment in `lunch`.

3. **`/json/2` is new in 19. XML-RPC and JSON-RPC are deprecated there, not deleted.** The 19.0 external API page says `/xmlrpc`, `/xmlrpc/2`, and `/jsonrpc` (services common, db, object) are scheduled for removal in Odoo 22 (fall 2028) / Odoo Online 21.1 (winter 2027). The 20.0 page adds: the **db** service was removed in Odoo 20 (fall 2026) and Online 19.1 (winter 2025); common and object stay until 22. `odoo/service/db.py` returns HTTP 200 on 18.0 and 19.0 and HTTP 404 on 20.0. Controllers decorated `@route(type='jsonrpc')` (called `type='json'` through 18) are explicitly outside that notice. [19.0 external API](https://www.odoo.com/documentation/19.0/developer/reference/external_api.html), [20.0 external API](https://www.odoo.com/documentation/20.0/developer/reference/external_api.html).

4. **Access control is two models in 19 and one model in 20.** 19.0 documents `ir.model.access` (four booleans) plus `ir.rule` (`domain_force`). 20.0 documents a single `ir.access` with `operation` (a subsequence of `"crud"`) and `domain`. `addons/account/security/` ships `ir.model.access.csv` on 19.0 and `ir.access.csv` on 20.0. `res.groups.category_id` in the 19 security page is `res.groups.privilege_id` on the 20 page. [19 security](https://www.odoo.com/documentation/19.0/developer/reference/backend/security.html), [20 security](https://www.odoo.com/documentation/20.0/developer/reference/backend/security.html).

5. **The roadmap’s tier names and the “~36% l10n is static” figure do not survive a file scan.** `docs/OMARCHY-AND-PLUGIN-ROADMAP.md` calls the sandboxed Python bridge Tier 2 and the funded Rust port Tier 3, and treats all 240 `l10n_*` modules as Tier 1 (~36% of ~671). This document uses the numbering in the S5 brief. Crosswalk:

   | This spec | Roadmap name | What it actually is |
   |---|---|---|
   | Tier 1 | Tier 1 `statera pons pack` | Declarative data, ACL, fields, views. No Python runtime. |
   | Tier 2 | (not the roadmap’s Tier 2) | Closed-subset Python → Rust/WASM skeleton + a Lean obligation. |
   | Tier 3 | Roadmap Tier 2 bridge | Untrusted sidecar. JSON-2 + `statera.thread/1` only. |
   | Funded factory | Roadmap Tier 3 `statera pons port` | Graduation of Tier 2/3 modules that pass the differential gate. |

   Of 655 manifests on the pinned 20.0 tree, 240 are `l10n_*`. A server-side heuristic (definition in §8) puts those 240 at Tier 1 **16 (6.7%)**, Tier 2 **154 (64.2%)**, Tier 3 **70 (29.2%)**. Counting every `l10n_*` directory as a static pack overstates what `pons pack` can compile today. Today’s compiler (`crates/statera-store/src/pons.rs`) reads `account.account-*.csv` and `account.tax-*.csv` only.

6. **A general Python-to-Rust transpiler is not an S5 deliverable.** RustPython-as-interpreter inside the Statera process would put a Python runtime back in the core and fight `proof/BridgeSafety.lean`. tree-sitter-python (or `rustpython-parser`) is the analyzer. The emitter accepts a closed statement subset (§9). Everything else is Tier 3, with a proof obligation file, not a fake proof.

7. **OWL is 2.8.4 on 18 and 19, and 3.0.0-beta.2 on 20.** The 18.0 and 19.0 copies of `addons/web/static/lib/owl/owl.js` are both 260,333 bytes and contain `version = "2.8.4"`. The 20.0 bundle is 239,740 bytes and contains `version = "3.0.0-beta.2"`, with an embedded build stamp `2026-12-01T15:46:49.893Z`. [18 owl.js](https://github.com/odoo/odoo/blob/18.0/addons/web/static/lib/owl/owl.js), [19 owl.js](https://github.com/odoo/odoo/blob/19.0/addons/web/static/lib/owl/owl.js), [20 owl.js](https://github.com/odoo/odoo/blob/20.0/addons/web/static/lib/owl/owl.js).

8. **Odoo Online’s “Custom plan” sentence is a hosting product rule, not a Community source switch.** Both external-API pages say external API access is unavailable on One App Free and Standard. The Community tree still contains `addons/rpc/controllers/json2.py` on 19.0 and 20.0. Statera implements the protocol. It does not implement the odoo.com price gate.

`frozendict` is not gone in 20. `addons/rpc/controllers/json2.py` on 20.0 still imports it. `model_classes.py` on 19.0 imports both `MappingProxyType` and `frozendict`. Treat “frozendict was replaced” as unverified.

## 1. Platform delta, 18 → 19 → 20

| | 18.0 | 19.0 | 20.0 |
|---|---|---|---|
| Python floor | `(3, 10)` in [`odoo/__init__.py`](https://github.com/odoo/odoo/blob/18.0/odoo/__init__.py) | `MIN_PY_VERSION = (3, 10)`, `MAX_PY_VERSION = (3, 14)` in [`odoo/release.py`](https://github.com/odoo/odoo/blob/19.0/odoo/release.py) | `(3, 12)` … `(3, 14)` in [`odoo/release.py`](https://github.com/odoo/odoo/blob/20.0/odoo/release.py) |
| PostgreSQL floor | No `MIN_PG_VERSION` in `release.py`. [`odoo/sql_db.py`](https://github.com/odoo/odoo/blob/18.0/odoo/sql_db.py) comments that supported servers are PostgreSQL > 10. A single integer floor was not found in the files opened. | `MIN_PG_VERSION = 13` | `MIN_PG_VERSION = 16` |
| License classifier | `LGPL-3` in `release.py` on all three | same | same |
| ORM layout | `odoo/models.py`, `odoo/fields.py`, `odoo/api.py`. `odoo/orm/` is HTTP 404. | `odoo/orm/` (`domains.py`, `decorators.py`, `model_classes.py`, `table_objects.py`, `models.py`, `fields*.py`). `odoo/osv/` still present. `odoo/http.py` is a file. | `odoo/osv/` absent from the top-level `odoo/` listing. `odoo/http/` is a package. `get_public_method` imported from `odoo.models` (19 imported it from `odoo.service.model`). |
| SQL constraints | `_sql_constraints` list, installed | `models.Constraint`, `Index`, `UniqueIndex`. Old attribute warns and is ignored. | Same classes. `_add_sql_constraints` applies `_table_objects`. |
| Domains | Prefix lists + `expression.AND` / `OR` | `Domain` AST, still accepts prefix lists | Same AST. Security compilation moves onto it (§4). |
| Record rules | `ir.model.access` + `ir.rule` | same, and `ir.rule._compute_domain` already returns a `Domain` | `ir.access` only. CSV header changes (§4). |
| External API | XML-RPC `/xmlrpc`, `/xmlrpc/2` and JSON-RPC `/jsonrpc` | `/json/2/<model>/<method>` added. Old RPC deprecated, removal targeted at 22. | `odoo/service/db.py` gone. common + object still documented until 22. Route gains `bearer_scope='rpc'`. |
| Frontend | OWL **2.8.4** | OWL **2.8.4** (same bundle size as 18) | OWL **3.0.0-beta.2** |
| `selection_add` | On `fields.Selection` inside the monolithic `odoo/fields.py` | Moved to `odoo/orm/fields_selection.py`. `selection_add` must be a list. | Same file. Assertion accepts a list or a tuple. |

`version_info` on the fetched `release.py` is `(19, 0, 0, 'final', 0, '')` and `(20, 0, 0, 'final', 0, '')`. Those files describe released series, not a pre-release marker.

## 2. Model registration, inheritance, MRO

Source of the class-construction rules: the comment and `add_to_registry` in [`odoo/orm/model_classes.py`](https://github.com/odoo/odoo/blob/19.0/odoo/orm/model_classes.py) (19.0; 20.0 is the same function, file grew from 633 to 666 lines). Official attribute list: [ORM API, 19.0](https://www.odoo.com/documentation/19.0/developer/reference/backend/orm.html).

Odoo keeps two kinds of classes.

- A **model definition** is the class written in an addon. `is_model_definition` is true when the class is a `MetaModel` and `pool` is `None`.
- A **model class** is what the registry stores and what recordsets instantiate. It is built when the registry loads. Its parents are the definition classes for that `_name`, in reverse module order, plus the model class of any other model it `_inherit`s.

The comment in that file gives the MRO the registry actually builds. For a model `a` defined by classes A1, A2, A3 (A3 loaded last), the registry class `a` has MRO `[a, A3, A2, A1, Model]`. When model `b` is defined with `_inherit = ['a', 'b']` and `a` is later extended, the MRO of `b` includes the registry class of `a`, so extensions of `a` are visible on `b` without `b` restating them. Parent names always gain `'base'` except for `base` itself.

Three inheritance shapes, unchanged in spirit from 18 through 20, and still the ones `inspect` must tell apart:

| Spell | Effect | Pons reading |
|---|---|---|
| `_name = 'x'` and `_inherit` unset or not containing `'x'` | New model. | Emit a new Statera model. |
| `_inherit = 'x'` or `['x']` and `_name` unset | In-place extension of `x`. | Patch model `x`. Order is module dependency order, then the registry’s reverse definition order. |
| `_name = 'y'` and `_inherit = 'x'` or a list | Classical inheritance. New model, copies fields and methods. | New model with a parent. |
| `_inherits = {'parent.model': 'parent_id'}` | Delegation. The child does not store the parent’s fields. Reads and writes go through the many2one named in the dict. | Do not copy columns. Emit a delegation edge. `inspect` flags this Tier 2 at best, Tier 3 if the child overrides write paths. |

`_check_inherits` requires the delegation field to exist and be a many2one. If two parents define the same field name, the later entry in `_inherits` wins (ORM doc warning).

Field objects are shared across registries when a single definition owns them. An override on a second definition rebuilds the field on the registry class, and that copy is not shared. Magic fields (`id`, `display_name`, …) are attached to the defining class so they can be shared. `inspect` records every definition site; it does not try to emulate registry sharing.

### `selection_add`

Documented on 19.0 [ORM API, Selection](https://www.odoo.com/documentation/19.0/developer/reference/backend/orm.html) and implemented in [`fields_selection.py`](https://github.com/odoo/odoo/blob/19.0/odoo/orm/fields_selection.py) (20.0 twin allows a tuple as well as a list).

- `selection` is a list of `(value, label)`, a callable, or a method name.
- `selection_add` inserts pairs, or singletons `(value,)` that mean “this existing value anchors the insertion point”. The documented example: `selection = [('a','A'), ('b','B')]` plus `selection_add = [('c','C'), ('b',)]` yields `[('a','A'), ('c','C'), ('b','B')]`.
- Replacing `selection` outright logs a warning and tells the author to use `selection_add`.
- `ondelete` maps each added value to `'set null'` (default), `'cascade'`, `'set default'`, or `'set <value>'`.
- `selection_add` on a related field is ignored, with a warning.

`inspect` emits the merged selection only when every contributor is a literal list. A callable selection is Tier 2 or 3.

### Constraints and indexes

Official shapes, [ORM API “Constraints and indexes”](https://www.odoo.com/documentation/19.0/developer/reference/backend/orm.html) and [`table_objects.py`](https://github.com/odoo/odoo/blob/19.0/odoo/orm/table_objects.py):

```text
_my_check = models.Constraint("CHECK (x > y)", "x > y is not true")
_name_idx = models.Index("(last_name, first_name)")
_name_uq  = models.UniqueIndex("(code)", "Code must be unique")
```

The attribute name must start with `_`, so it cannot collide with a field. The SQL object name is `{table}_{attribute_without_leading_underscore}`. `Constraint` takes a SQL fragment (`CHECK …`, `UNIQUE (…)`, or a foreign key) and a message that is either a string or a callable `(env, diagnostics) -> str`. `Index` takes a string or a callable `(registry) -> str` and emits `CREATE INDEX …`. `UniqueIndex` is `Index` with `unique = True` plus a message. Empty definitions are not created.

`inspect` accepts only string definitions. A callable definition is Tier 3 (it can see the registry). The message callable is Tier 3. The SQL text is stored as data for a human or a later checker; Pons does not execute it against Statera’s database. `BridgeSafety` already refuses raw SQL from a bridge call.

Old tuple form, 18 and earlier, which 19+ will not install:

```text
_sql_constraints = [("name_uniq", "unique(name)", "The name must be unique")]
```

`inspect` on a 19/20 addon reports each of these as `legacy_sql_constraints` with severity `data-loss`: the registry warns and creates nothing. The suggested spelling keeps the database name: the tuple key `name_uniq` becomes the attribute `_name_uniq`.

Python constraints stay `@api.constrains` (§3). The old `_constraints` attribute gets the same “no longer supported” warning.

## 3. Compute, constraint, and onchange graph

Decorators live in [`odoo/orm/decorators.py`](https://github.com/odoo/odoo/blob/19.0/odoo/orm/decorators.py) (19.0, 372 lines; 20.0, 333 lines, same public decorators, the local `warnings.deprecated` shim dropped because 20 requires Python 3.12). Each decorator stamps the function and returns it:

| Decorator | Attribute | Trigger |
|---|---|---|
| `@api.depends('a', 'b.c')` | `_depends` | Recompute when a dependency changes. Dotted paths allowed. Depending on `id` raises `NotImplementedError`. A single callable argument is allowed and is invoked with the model to get the names. |
| `@api.depends_context('pricelist', 'company', 'uid', 'active_test')` | `_depends_context` | Non-stored computes. `company`, `uid`, and `active_test` are special. Keys must be hashable. |
| `@api.constrains('a', 'b')` | `_constrains` | After create/write if a named field is in the vals. Dotted names are ignored. Must raise `ValidationError`. Fields absent from the write do not fire it; a create override is required to force the check. |
| `@api.onchange('partner_id')` | `_onchange` | Form UI only, on a pseudo-record. Dotted names ignored. CRUD on that recordset is undefined. A one2many cannot onchange itself ([odoo/odoo#2693](https://github.com/odoo/odoo/issues/2693)). Return value may be `{'warning': {title, message, type}}`. |
| `@api.ondelete(at_uninstall=False)` | `_ondelete` | Called from `unlink`. `at_uninstall=False` skips the check during module uninstall. |
| `@api.model` | `_api_model` | `self` is a model, not a meaningful recordset. On `create`, it is rewritten to `@api.model_create_multi`. |
| `@api.model_create_multi` | `_api_model` | `create(vals)` or `create([vals, …])`. |
| `@api.private` | `_api_private` | Not callable over RPC. A leading `_` means the same thing ([security page](https://www.odoo.com/documentation/19.0/developer/reference/backend/security.html)). |
| `@api.readonly` | `_readonly` | JSON-2 may use a read-only cursor. The 19/20 controller walks the MRO and honors this flag. |
| `@api.autovacuum` | `_autovacuum` | Private method, picked up by `ir.autovacuum`. |

`precompute` is a field parameter, present in 18 (`odoo/fields.py`) and 19 (`odoo/orm/fields.py`). It is meaningful only when the field also has `compute` and `store`. The field is then computed before INSERT. The setup warns and clears the flag when a precomputed stored field depends on a stored computed field that is not itself precomputed. Walking through a many2one stops that check, because the related row already exists. `store=False` computes on read and is not written as a column.

Pinned 20.0 addon file counts (path match, tests included, one file can carry several):

| Marker | Python files |
|---|---|
| `@api.depends` | 1,037 |
| `@api.constrains` | 338 |
| `@api.onchange` | 248 |
| `@http.route` | 162 |

The compute graph `inspect` emits is the union of `_depends` edges plus `precompute` / `store` / `readonly` / `compute` method name. It does not execute the method. A body that is not in the closed subset of §9 is an edge with `tier: 3` and the method name, so the report can still draw the graph.

Method order expected by the project, for the skeleton emitter, is the [19.0 coding guidelines](https://www.odoo.com/documentation/19.0/contributing/development/coding_guidelines.html): private attrs, defaults, fields, SQL constraints, compute/inverse/search, selection methods, constrains and onchanges, CRUD, `action_*`, everything else.

## 4. Domains, ACL, and record rules

### Domain AST

[`odoo/orm/domains.py`](https://github.com/odoo/odoo/blob/19.0/odoo/orm/domains.py) (19 and 20). The module comment is the grammar:

- The AST is a predicate. N-ary `AND` and `OR`, unary `NOT`, constants `TRUE` and `FALSE`, and conditions `(expression, operator, value)`.
- The legacy list form is prefix at the outer level only: `'&'` and `'|'` are binary, `'!'` is unary. `['&', '!', cond1, '|', cond2, cond3]` means `(not cond1) and (cond2 or cond3)`.
- A condition is infix. `expression` is usually a field name, and dotted paths are defined as equivalent to the `any` operator.
- Constructors the security code actually uses: `Domain(list_or_prefix)`, `Domain(field, operator, value)`, `Domain.AND`, `Domain.OR`, `Domain.TRUE`, `Domain.FALSE`, `~domain`, `domain & other`, `domain.optimize(model)`.

Operators worth teaching the Rust domain type, from the same file’s condition handling and the 19.0 docs: `=`, `!=`, `<`, `>`, `<=`, `>=`, `=?`, `in`, `not in`, `like`, `ilike`, `not like`, `not ilike`, `child_of`, `parent_of`, `any`, `any!`, and on 20 the security compiler also emits operator `access` (a record matches when the user has that operation on the related record). Date-domain DSL extensions exist in this module; `inspect` preserves unknown operators as opaque atoms rather than guessing.

The 19 and 20 security pages both forbid concatenating raw domain lists (`domain += security_domain`) because a user-supplied `'|'` can capture the next term. The safe form is `Domain(...) & Domain('user_id', '=', uid)`. Pons parses with an owned AST and rejects string-concatenated domains.

`ir.rule.domain_force` and `ir.access.domain` are Python expressions, not JSON. The official eval context is `time`, `user`, `company_id`, `company_ids`. `inspect` accepts `ast.literal_eval` of a list or tuple. Anything that needs `safe_eval` (attribute access on `user`, calls to `time`) is tagged `domain_eval: safe_eval` and is Tier 1 only as data: Statera evaluates it with an explicit allowlist (`user.id`, `user.company_id.id`, `company_ids`), never with Python `eval`.

### 19.0 — two tables

[Security, 19.0](https://www.odoo.com/documentation/19.0/developer/reference/backend/security.html). CSV header taken from [`addons/account/security/ir.model.access.csv`](https://github.com/odoo/odoo/blob/19.0/addons/account/security/ir.model.access.csv):

```text
id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink
```

`model_id:id` is an XML id such as `model_account_cash_rounding`. An empty `group_id` grants the ACL to every user, including portal and public.

`ir.rule` ([`ir_rule.py` on 19.0](https://github.com/odoo/odoo/blob/19.0/odoo/addons/base/models/ir_rule.py)):

- `domain_force` is text. `_compute_domain(model_name, mode='read')` returns a `Domain`.
- Global rules (no groups) are appended to a list that is later `Domain.AND`’d. Group rules are `Domain.OR`’d, and that disjunction is itself appended to the AND list.
- Delegation: for each stored `_inherits` parent field, the parent domain is wrapped as `Domain(parent_field, 'any', parent_domain)` and treated as a global term.
- `perm_read` / `perm_write` / `perm_create` / `perm_unlink` on a rule select which operations the rule applies to. They default to all four. On an ACL row the same names grant the operation. The two meanings must not be merged in the parser.

### 20.0 — one table

[Security, 20.0](https://www.odoo.com/documentation/20.0/developer/reference/backend/security.html). CSV header from [`addons/account/security/ir.access.csv`](https://github.com/odoo/odoo/blob/20.0/addons/account/security/ir.access.csv):

```text
id,name,model_id,group_id/id,operation,domain
access_account_cash_rounding_readonly,account.cash.rounding,account.cash.rounding,account.group_account_readonly,r,
account_cash_rounding_comp_rule,Account cash rounding multi-company,account.cash.rounding,,crud,"['|', ('company_id', '=', False), ('company_id', 'parent_of', company_ids)]"
```

`model_id` is the technical model name, not an XML id. `group_id/id` is an XML id. Empty `group_id` is a **restriction** (global), which is the opposite intuition from an empty group on 19’s ACL. `operation` is a subsequence of `crud`: the account module uses `r` and `crud`. The multi-company rule is a restriction whose domain is still a prefix list, quoted so the CSV stays one row.

Compilation, [`Model._access_domain`](https://github.com/odoo/odoo/blob/20.0/odoo/orm/models.py) (the function ends with this return):

```text
Domain.OR(permissions) & Domain.AND(restrictions)
```

- Group rows whose `operation` covers the requested operation become `permissions`.
- Rows with `group_id` false, and stored `_inherits` parent domains wrapped in `any`, become `restrictions`.
- The user’s group set is extended with `False` so global rows match.
- Domain text is `safe_eval`’d in `_eval_context()` and then parsed by `Domain()`.
- `sudo` short-circuits `has_access` to true.
- `check_access(operation)` raises `AccessError` from `ir.access` when the domain is false (no model permission) or when a record fails the domain.

`inspect` normalizes both eras into one internal record:

```json
{
  "model": "account.cash.rounding",
  "group_xmlid": "account.group_account_readonly",
  "global": false,
  "operations": ["read"],
  "domain": ["&", ["company_id", "=", false], ["company_id", "parent_of", "$company_ids"]],
  "source": "ir.access.csv",
  "odoo_series": "20.0"
}
```

A 19 ACL row with four booleans expands to up to four of these records with an empty domain (model-wide grant). A 19 rule with a domain becomes one record per selected operation, `global: true` when `group_id` is empty.

## 5. Views, XPath, RNG, QWeb

View rows are `ir.ui.view`. The architecture is XML, interpreted by the JS client. [View architectures, 19.0](https://www.odoo.com/documentation/19.0/developer/reference/user_interface/view_architectures.html). Inheritance mechanics also in the [inheritance tutorial](https://www.odoo.com/documentation/19.0/developer/tutorials/server_framework_101/12_inheritance.html) and in [`ir_ui_view.py` on 20.0](https://github.com/odoo/odoo/blob/20.0/odoo/addons/base/models/ir_ui_view.py), which branches on `position` values `after`, `before`, `inside`, `replace`, `attributes`, and `move`.

### Root elements

| Type | Root | Notes from the 19.0 architectures page |
|---|---|---|
| form | `<form>` | `string`, `create`, `edit`, `duplicate`, `delete`, `js_class`. Children: `field`, `label`, `button`, `chatter`, `group`, `sheet`, `notebook`/`page`, `newline`, `separator`, `header`, `footer`. |
| list | `<list>` | The previous root name was `tree`. `inspect` accepts both and records `legacy_tree_root` when it sees `tree`. |
| search | `<search>` | No root attributes. Children: `field`, `filter`, `separator`, `group`, `searchpanel`. Field domains are AND-combined. |
| kanban | `<kanban>` | Cards. The client loads at most ten columns. |
| graph | `<graph>` | `type` `bar` (default), `pie`, `line`. Only `field` children. `type="measure"` on the last field. Non-stored computed fields cannot be aggregated. |
| pivot | `<pivot>` | Aggregations. `disable_linking`, `display_quantity`, `default_order`. |
| calendar, activity | `<calendar>`, `<activity>` | Present on the same page. Tier 1 as XML, Tier 3 if they need a custom `js_class`. |
| qweb | no fixed root | `type` must be set explicitly on the view, because it cannot be inferred. |

Modifiers `readonly`, `required`, `invisible`, `domain`, `context`, and `options` are Python expressions in a tiny environment: field names of the view, `id`, `parent` inside subviews, `context`, `uid`, `today` (`YYYY-MM-DD`), `now` (`YYYY-MM-DD hh:mm:ss`). `column_invisible` is the list-view special case. These expressions are Tier 1 data with `needs_expr_interpreter: true`. They are not Tier 2 business logic, and they are not passed to Python.

`groups` on a node is a comma-separated XML-id list. A leading `!` excludes a group.

Form buttons: `type="object"` calls a method on the current record with the context; `type="action"` loads an `ir.actions` XML id and sets `active_model` / `active_id`. `special` is `save` or `cancel`.

### XPath inheritance

An extension view sets `inherit_id` and puts, in `arch`, one or more specs. A spec is an `<xpath expr="…">` or any element that matches the first node with the same tag and the same attributes (`position` and `version` ignored). `field name="…"` matches the first field of that name. QWeb adds the `hasclass(*classes)` XPath function.

`position` defaults to `inside`.

| Position | Effect |
|---|---|
| `inside` | Append the spec body to the matched node. |
| `before` / `after` | Insert as a sibling. |
| `replace` | Replace the match. A `$0` node in the new body stands for the original element. |
| `attributes` | Child `<attribute name="…">` elements add, change, or (when empty) remove attributes. |
| `move` | Only legal as a child of a `replace` whose `mode` is `inner`. Moves an existing node instead of copying it. |

`inspect` builds a view graph (`xml_id`, `inherit_id`, `model`, `type`, list of specs) and does not require the parent view to be in the same addon. A dangling `inherit_id` is a warning, not a hard error, because the parent may live in a dependency. Applying the specs in dependency order is a pure function and stays Tier 1. Specs whose `expr` is not a static string, or whose body contains `t-raw`, are flagged. The 20.0 security page’s own example has moved the safe output directive to `t-out`; 19.0’s page still shows `t-esc` in that example. `inspect` accepts both `t-esc` and `t-out`, and flags `t-raw` as an XSS-shaped node.

RELAX NG: `odoo/addons/base/rng/common.rng` is HTTP 200 on 19.0. The architectures page says most views have a `*.rng`, and some do not (HTML content, or performance). S5 validates XML well-formedness and the root-tag table above. Full RNG validation is a later check once the per-view schemas are enumerated from that tree, not a guess from memory.

### QWeb PDF reports

[QWeb Reports, 19.0](https://www.odoo.com/documentation/19.0/developer/reference/backend/reports.html).

- A report is an `ir.actions.report` plus a QWeb template. PDF rendering is wkhtmltopdf. HTML and PDF URLs are `/report/html/<xmlid>/<id>` and `/report/pdf/<xmlid>/<id>`.
- The template context always has `time`, `user`, `res_company`, `website`, `web_base_url`, `context_timestamp`. The default report also passes `docs`, `doc_ids`, `doc_model`.
- `t-call="web.html_container"` and `t-call="web.external_layout"` are the usual wrappers. `t-lang` on a `t-call` renders that template in another language. It does nothing on any other tag.
- A custom report model is `report.<module.report_name>`, an `AbstractModel`, method `_get_report_values(docids, data=None)`. If it exists, the default `docs` / `doc_ids` / `doc_model` are **not** injected. That Python class is Tier 2 when the body is closed, Tier 3 otherwise.
- Paper formats are `report.paperformat` rows (`format`, `dpi` default 90, margins in mm, `orientation`).
- Report CSS must be added to the report assets bundle (`web.reports_assets_common` / the inherit name used in the module). Putting a font only in `web.assets_backend` does not make it available to PDF.

Statera does not shell out to wkhtmltopdf inside the core. Tier 1 report templates are stored and can be rendered later by a separate WASM or sidecar HTML step. A template that calls `/report/barcode/…` is Tier 3 until a barcode renderer exists.

## 6. `/json/2` and the Statera parity surface

Normative write-up: [19.0 external API](https://www.odoo.com/documentation/19.0/developer/reference/external_api.html) and [20.0 external API](https://www.odoo.com/documentation/20.0/developer/reference/external_api.html). The route that implements it is [`addons/rpc/controllers/json2.py`](https://github.com/odoo/odoo/blob/19.0/addons/rpc/controllers/json2.py) (90 lines on both series; the 20.0 diff is the import path and `bearer_scope='rpc'`).

### Request

```http
POST /json/2/<model>/<method> HTTP/1.1
Host: <required by HTTP/1.1>
Authorization: bearer <api-key>
Content-Type: application/json; charset=utf-8
X-Odoo-Database: <name>          # when one host serves several databases
User-Agent: <recommended>
```

The documented scheme token is the lowercase word `bearer`, then a space, then the key. Body is one JSON object:

| Key | When |
|---|---|
| `ids` | Array of ints. Omit or empty when the method is `@api.model`. |
| `context` | Optional object. Example `{"lang": "en_US"}`. Applied with `with_context` before the call. |
| every other key | A named parameter of the method. There are no positional arguments. |

The controller binds `signature.bind(records, **kwargs)` and turns a `TypeError` into HTTP 422. Calling an `@api.model` method (`func._api_model`) with a non-empty `ids` is also 422, message `cannot call <model>.<method> with ids`.

Unknown model: HTTP 404, `the model '<model>' does not exist`. Unknown public method: HTTP 404 from `get_public_method`. `GET`/`PUT`/`DELETE`/`PATCH` on `/json/2` or `/json/2/<anything>` hit a catch-all that returns 404, body text `Did you mean POST /json/2/<model>/<method>?`.

If the method’s MRO has `_readonly`, the route asks for a read-only cursor. `save_session` is false.

### Response

Success is HTTP 200 and `Content-Type: application/json`. The body is the JSON value returned by the method, not a JSON-RPC envelope. A recordset return is replaced by `result.ids` before serialization. The documented `search_read` example returns:

```json
[{"id": 25, "name": "Deco Addict"}]
```

Failure is HTTP 4xx or 5xx and a JSON object:

| Field | Meaning |
|---|---|
| `name` | Fully qualified Python exception name. The documented 401 example is `werkzeug.exceptions.Unauthorized`. |
| `message` | Usually `arguments[0]`. |
| `arguments` | The exception’s arguments. The 401 example is `["Invalid apikey", 401]`. |
| `context` | The context the request used. |
| `debug` | Traceback string. |

Status codes the docs and the controller actually name:

| Status | Cause |
|---|---|
| 200 | Method returned. |
| 401 | Invalid API key (`Invalid apikey`). |
| 403 | `res.users.apikeys/revoke` called with a key that is not valid. |
| 404 | Unknown model, unknown public method, or wrong verb / shape. |
| 422 | Signature mismatch, `ids` passed to an `@api.model` method, or programmatic key generation over the limit. |

Each call is its own SQL transaction: commit on success, rollback on error. The page states you cannot chain calls in one transaction, and points at PostgreSQL Repeatable Read. Business methods that must be atomic are a single `action_*` call (`sale.order.action_confirm` is the documented example). Statera parity keeps that rule: one HTTP call, one kernel transaction, no multi-call transaction cookie.

### Keys

Created in Preferences → Account Security → New API Key. Description plus duration are required. The server refuses a duration over three months. The value is a 160-bit random token, shown once.

Programmatic generation is `POST /json/2/res.users.apikeys/generate` with `key`, `scope` (`"rpc"` or `null`), `name`, `expiration_date` (`YYYY-MM-DD`). Default permission is Settings administration, unless system parameter `base.enable_programmatic_api_keys` is true. Default cap is 10 keys (`base.programmatic_api_keys_limit`). Revocation is `POST /json/2/res.users.apikeys/revoke` with `{"key": "…"}`. The caller’s key and the revoked key may differ, which is how rotation works: authenticate with the new key, revoke the old one.

The current user id, with no `ids`, is `POST /json/2/res.users/context_get`. Version, replacing `common.version()`, is `GET /web/version`, body `{"version_info": [19, 0, 0, "final", 0, ""], "version": "19.0"}` in the 19.0 example. The 20.0 page still shows that 19.0 sample under the same heading; Statera should return its own version array, not copy the sample.

Both pages mark the “Dynamic Documentation” section **Under construction**, and both also say a database’s `/doc` page lists the models. Those two sentences disagree. `inspect` does not depend on `/doc`.

Access checks on the call are the normal ACL and record rules of the key’s user. Private methods and `_` names are not exposed. Public methods are not automatically ACL-checked except through CRUD the method itself performs (the security page’s warning). Statera’s parity endpoint therefore runs the method only after `checkBridgeCall` in [`proof/BridgeSafety.lean`](../../proof/BridgeSafety.lean): no raw SQL, no cross-company record, no mutation of a posted document, no unbalanced post, no unsigned audit.

### What Statera exposes

Native routes, same shapes, implemented in Rust (the existing `/json/1/` handlers in `crates/statera-cli/src/web.rs` are a narrower accounting surface and are not this protocol):

- `POST /json/2/<model>/<method>` with the header and body above.
- Success body is the bare JSON value. Record-like results are arrays of ids or arrays of objects, matching the method.
- Errors use the five-field object. `debug` is omitted unless the server is in an explicit admin-debug mode. Stack traces must not leak filesystem layout by default.
- `Authorization` scheme compared case-insensitively, because HTTP auth schemes are case-insensitive, while every official example uses lowercase `bearer`.
- API keys are Statera keys. The three-month Odoo cap is their product policy; record it as compatibility behavior for clients that rotate on that schedule, and make the Statera lifetime a server setting defaulting to the same 90 days so stock clients work.
- `X-Odoo-Database` is accepted and ignored when the process has one company vault, and required when it has several.
- One call, one transaction.
- Methods Statera does not implement return 404 with `name` set to a stable Statera error id, not a fake Python path.

Out of scope for parity: `/xmlrpc`, `/jsonrpc`, and `/web/database/*`. Those are the deprecated surface. A client still on them gets a 410 response whose `message` names `/json/2` and the removal schedule above.

## 7. OWL registries and asset bundles

The web client is mid-migration from the old widget system to OWL components. The 19.0 [framework overview](https://www.odoo.com/documentation/19.0/developer/reference/frontend/framework_overview.html) says new work should be OWL, and that “component” means OWL while “widget” means the legacy class. 18 and 19 ship OWL 2.8.4. 20 ships OWL 3.0.0-beta.2. A Tier 2 server transpile does not carry the UI. Any addon with `.js` under it is Tier 3 for the client part even when the Python is Tier 1.

Registries are `registry.category("<name>")`. Names observed in `addons/web/static/src` on the pinned 20.0 tree include `views`, `fields`, `actions`, `services`, `formatters`, `dialogs`, `error_handlers`, `error_notifications`, `cogMenu`, `favoriteMenu`, `public.interactions`, `public_components`, `sample_server`. View registration is `registry.category("views").add("list", listView)` (and `kanban`, `calendar`, `pivot`, `graph`). Field widgets register on `fields`. `inspect` records `registry.category("<c>").add("<key>"` as a client extension and sets the module tier to at least 3.

Asset bundles are declared in `__manifest__.py` under `assets`, a dict of bundle name to a list of files or operations. [Assets, 19.0](https://www.odoo.com/documentation/19.0/developer/reference/frontend/assets.html). The bundles that matter, and that `addons/web/__manifest__.py` on 20.0 still defines:

| Bundle | Role |
|---|---|
| `web.assets_common` | Shared low-level client, including the module loader. |
| `web.assets_backend` | Backend web client, views, field widgets. |
| `web.assets_backend_lazy` | Lazy backend slice. 20.0 manifest includes it. |
| `web.assets_frontend` | Public website, portal, eCommerce. |
| `web.assets_frontend_minimal` | Small frontend prelude. |
| report bundle (`web.reports_assets_common` in the reports page) | PDF/HTML report CSS only. |

Operations inside a bundle list: a plain path appends; directives include `before`, `after`, `replace`, `remove`, `include`, `prepend`. A directive that names a target file requires that file to exist earlier in the bundle order. `inspect` parses the dict and does not bundle JavaScript.

Module hooks, from the [19.0 manifest reference](https://www.odoo.com/documentation/19.0/developer/reference/backend/module.html): `pre_init_hook`, `post_init_hook`, and `uninstall_hook` are strings naming a function in the addon’s `__init__.py`. Each receives an `env`. Their presence forces Tier 3, because the body is arbitrary Python that runs at install. `external_dependencies.python` and `.bin` also force Tier 3. `license` defaults to `LGPL-3`. The same page lists `OEEL-1` and `OPL-1` as legal values; `inspect` refuses those manifests (exit 3) so a proprietary addon never enters the factory. `auto_install` may be a bool or a list of dependencies. `data` loads on install, `demo` only in demo mode.

## 8. What fraction of Community actually falls in each tier

OCA was **not** scanned. There is no OCA percentage in this document. The tool in §9 is how an OCA checkout gets one.

Universe: 655 directories under `addons/` that contain `__manifest__.py` on commit `0a8eb4c7`. 240 of those names start with `l10n_`. 21 names start with `test_` or `theme_` (655 − 634 non-test).

Heuristic, applied by reading source, not by importing it:

- **Server Tier 3** if any non-test Python file contains `@http.route` or `http.Controller`, or `cr.execute` / `.env.cr` / `SQL(`, or `eval(` / `safe_eval(`, or the manifest has a Python `external_dependencies` entry or any of the three init hooks.
- **Server Tier 1** if it is not Tier 3 and, outside `__init__.py` and `__manifest__.py`, there is no `def` and no `@api.depends` / `@api.constrains` / `@api.onchange`.
- **Server Tier 2** otherwise.
- **Full tier** is 3 when the server tier is 3 or the addon contains any `.js` file. Otherwise it equals the server tier.

This over-calls Tier 3 (one `SQL(` or one hook poisons the module) and over-calls Tier 2 (a module with a single trivial method is not automatically inside the closed subset). It is a ceiling on Tier 1, not a promise that Tier 2 will transpile.

| Cut | n | Tier 1 | Tier 2 | Tier 3 |
|---|---:|---:|---:|---:|
| Full module, all addons | 655 | 45 (6.9%) | 219 (33.4%) | 391 (59.7%) |
| Server only (JS ignored) | 655 | 57 (8.7%) | 323 (49.3%) | 275 (42.0%) |
| Full, excluding `test_*` and `theme_*` | 634 | 39 (6.2%) | 214 (33.8%) | 381 (60.1%) |
| Server, excluding tests and themes | 634 | 46 (7.3%) | 316 (49.8%) | 272 (42.9%) |
| `l10n_*`, full | 240 | 15 (6.2%) | 125 (52.1%) | 100 (41.7%) |
| `l10n_*`, server | 240 | 16 (6.7%) | 154 (64.2%) | 70 (29.2%) |

116 modules are Tier 3 only because they contain JavaScript (30 of those are `l10n_*`). Their Python can still be Tier 1 or 2. Server Tier 3 reasons, a module counted once per reason: `sql` 173, `http` 122, `hooks` 117, `eval` 10, `external_python` 5.

Reading that for the factory:

- The static pack compiler’s immediate universe is on the order of **7% of modules**, not 36%. Inside a Tier 2 or Tier 3 module the CSV/XML/ACL files are still Tier 1 parts. `inspect` reports both the module tier (the max) and the per-file tier, and the coverage percentage is the file ratio.
- About half of non-test modules are server Tier 2: they have methods and they did not trip the SQL/HTTP/hook rules. Only the closed subset of those methods is auto-converted. The rest of the file stays a quoted obligation.
- Localization charts are mostly Tier 2 Python (tax computation, fiscal-position helpers), with a real Tier 3 minority that runs SQL or hooks. German SKR03/SKR04 still want the hand-written chart already required by `docs/ENTERPRISE-PARITY-AND-DHH-SUITE.md`, fed by public HGB/DATEV numbers, not by importing `l10n_de`’s LGPL Python.

## 9. `statera pons inspect` (Slice S5)

Pure Rust. No Python process. Reads a directory. Writes a report. Does not load the addon, does not connect to Postgres, does not write into the Statera database.

```text
statera pons inspect <addon-dir> [--series 19.0|20.0] [--format json|md|both]
    [--out <path>] [--strict]
```

`--series` defaults from the manifest version’s major (`19.0.1.0.0` → 19.0) and falls back to 20.0 when the version is missing. `--strict` exits non-zero on Tier 3. Default exit codes:

| Code | Meaning |
|---|---|
| 0 | Report written. Module tier 1 or 2. |
| 2 | Usage, unreadable directory, or `__manifest__.py` missing / not a dict literal. |
| 3 | Manifest `license` is `OEEL-1`, `OPL-1`, `Other proprietary`, or anything outside the OSI list in the module docs. No report body beyond the refusal. |
| 4 | `--strict` and module tier is 3. |

The manifest is parsed as a Python literal (`ast::literal`-equivalent: strings, numbers, lists, dicts, tuples, `True`/`False`/`None`). A manifest that needs real Python execution is an error 2, with the file offset. That is a feature. `eval` of a manifest is how a static tool stops being static.

### What it extracts

From `__manifest__.py`: `name`, `version`, `license`, `depends`, `data`, `demo`, `assets`, `external_dependencies`, the three hooks, `auto_install`, `application`, `installable`.

From every `*.py` (skip `tests/` unless `--with-tests`): model classes, `_name`, `_inherit`, `_inherits`, `_description`, `_order`, `_rec_name`, field calls (`fields.Char`, `fields.Many2one`, …) with literal arguments, `selection` / `selection_add` / `ondelete`, `compute` / `store` / `precompute` / `readonly`, `models.Constraint` / `Index` / `UniqueIndex` string definitions, `_sql_constraints` if still present, decorator edges, `@http.route` paths, and imports that are not in `{odoo, odoo.api, odoo.exceptions, odoo.fields, odoo.models}` plus the stdlib modules the closed subset needs (`datetime` types only).

From `*.xml`: `ir.ui.view` records (model, type, inherit, xpath specs), `template` records, `menuitem`, `act_window`, `report` actions, `noupdate` flags.

From `ir.model.access.csv` (19) and `ir.access.csv` (20) and any CSV whose header matches those shapes: the normalized ACL records of §4. Other CSVs (`account.account`, `account.tax`, `res.country.state`) are listed as data files with row counts and header names, which is the input `pons pack` already understands for accounts and taxes.

### Closed subset (the only Tier 2 that raises coverage)

A method is `closed` when every statement is one of:

- `for record in self:` one level deep
- `record.<field> = <expr>` or `self.<field> = <expr>`
- `if` / `else` whose test is a comparison or a boolean combination of `<expr>`
- `raise ValidationError(<string literal or _(<string>)>)`
- `return` of a literal, a field, or a dict literal with literal keys (the onchange warning dict)

`<expr>` is a field read (`record.a`, `record.a.b` only if `b` is in the depends path), `None` / bool / int / float / string literal, arithmetic `+ - * /`, comparisons, `and`/`or`/`not`, `len` of a recordset, and `.upper()` / `.lower()` / `.strip()` on a string.

Anything else (`search`, `browse`, `create`, `write`, `unlink`, `sudo`, `env`, `cr`, `request`, `getattr`, `eval`, a nested function, a comprehension that calls a method, an import of `requests`, a second `for`) marks that method `closed: false` and the file Tier 3 if the method is the reason the module exists. The method is still listed. The emitter may generate a Rust function stub whose body is `unimplemented!("pons-obligation")` and a sibling `obligations/<method>.lean` that states the depends-edges and the `ValidationError` conditions it could see. The stub does not count toward coverage.

`@api.onchange` is closed only when it assigns fields. It is never emitted into the WASM kernel as a server method; it is recorded so a future UI can replay it. `@api.constrains` that only raises is the best Tier 2 case and should be the first emitter.

### Coverage

```text
auto_coverage_pct = 100 * (n_tier1_files + n_closed_tier2_files) / n_files
```

`n_files` counts `*.py` (except tests), `*.xml`, and `*.csv`. A Python file is `n_closed_tier2_files` only when every method is closed and the file has no Tier 3 marker. A file with no methods and only field declarations is Tier 1. `auto_coverage_pct` is a file ratio, not a line ratio and not a promise about runtime behavior.

### JSON report

```json
{
  "spec": "statera.pons.inspect/1",
  "addon": "l10n_example",
  "series": "20.0",
  "license": "LGPL-3",
  "depends": ["account"],
  "external_python": [],
  "hooks": [],
  "module_tier": 2,
  "server_tier": 2,
  "auto_coverage_pct": 81.3,
  "models": [
    {
      "name": "account.tax",
      "inherit": ["account.tax"],
      "inherits": {},
      "fields": [
        {"name": "l10n_xx_rate", "type": "float", "store": true, "compute": null}
      ],
      "constraints": [
        {"kind": "sql", "attr": "_rate_pos", "definition": "CHECK (l10n_xx_rate >= 0)", "message": "rate"}
      ],
      "methods": [
        {"name": "_compute_l10n_xx_rate", "decorators": ["depends"], "depends": ["amount"], "closed": true, "tier": 2}
      ]
    }
  ],
  "views": [
    {"xml_id": "l10n_example.tax_form", "model": "account.tax", "type": "form", "inherit": "account.tax_form", "specs": 2, "tier": 1}
  ],
  "acls": [
    {"model": "account.tax", "group_xmlid": "account.group_account_user", "global": false, "operations": ["read", "write", "create"], "domain": []}
  ],
  "files": [
    {"path": "models/tax.py", "tier": 2, "reasons": []}
  ],
  "reasons": []
}
```

`reasons` is the module-level set: `http`, `sql`, `eval`, `hooks`, `external_python`, `js`, `legacy_sql_constraints`, `license_refused`, `manifest_not_literal`.

### Markdown report

The `--format md` output starts with the module name, series, license, module tier, server tier, and `auto_coverage_pct`, then tables for models, fields, constraints, methods (with `closed`), views, and ACLs. The last section is “Not converted”, listing every method that failed the subset and the first disallowed node kind (`call:search`, `attr:env`, …).

S5 done means: `statera pons inspect` on `addons/account` of a local 20.0 checkout exits 4 under `--strict`, writes JSON that contains `account.move` and at least one `models.Constraint`, and `statera pons inspect` on a tiny fixture addon (one model, one stored field, one CSV ACL, no methods) exits 0 with `module_tier: 1` and `auto_coverage_pct: 100`. Both fixtures live in the crate’s tests. No Odoo source is copied into the crate.

## 10. Conversion factory and the license wall

Statera core stays `MIT OR Apache-2.0`. Odoo Community and the usual OCA modules are `LGPL-3` (`release.py` classifier; the manifest default is `LGPL-3`). LGPL code that is copied into the core repo, or statically linked into the `statera` binary, changes what that binary can be. The factory keeps three trees:

| Tree | License | Contents |
|---|---|---|
| `Statera` core | `MIT OR Apache-2.0` | Kernel, `pons inspect`, `pons pack`, the JSON-2 server, `BridgeSafety.lean`. No Odoo or OCA source, no generated port. |
| User checkout | whatever the addon says | Left where the user put it. `inspect` and `pack` read it. They do not vendor it. |
| `statera-oca-ports` (separate repo, only after a port is admitted) | `LGPL-3.0` for anything derived from an LGPL module, file header names the upstream addon and commit | WASM components and their Lean obligations. Never merged into the core repo. |

`inspect` exit 3 is the proprietary wall: `OEEL-1`, `OPL-1`, `Other proprietary`. A missing `license` key is recorded as `LGPL-3` (the documented default) and still goes to the LGPL port repo, not into core.

### Pipeline

One public Community container, one Statera process. The container is stock `odoo/odoo` at a pinned commit, Community only, started with an empty database and the addon’s dependencies. It is never given Statera’s database URL.

1. **License and structure.** `pons inspect`. Exit 3 stops the pipeline. Tier 3 modules skip codegen and go to step 5 as bridge-only.
2. **Tier 1 pack.** `statera pons pack` (existing) for account/tax CSVs, extended by S5 to emit ACL and view JSON next to the signed pack. The pack is ML-DSA-65 signed, as `SignedStateraPack` already is. Load it through `check_extension` (`proof/ExtensionSafety.lean`).
3. **Tier 2 skeleton.** For each `closed` method, emit a Rust function plus a `#[cfg(test)]` vector. The WASM component exports `pons.method/1` with the same named JSON parameters as `/json/2`. Non-closed methods emit an obligation file and no export.
4. **Differential.** For each exported method the harness:
   - builds a fixture through the container’s `/json/2` (create records, set fields),
   - calls the method on the container,
   - calls the WASM export with the same JSON,
   - compares canonical JSON (ids normalized to creation order, floats compared at 1e-6 for tax amounts).
   A mismatch deletes the export and demotes the method to an obligation. The container and the WASM do not share a database.
5. **Tier 3 sidecar.** The addon runs in its own container, network limited to Statera’s `/json/2` and `POST /threads/hooks/{source}`. The webhook body is the existing `ThreadWebhookEvent` (`spec` must be `statera.thread/1`; fields `id`, `time`, `source`, `type`, `actor.email`, `thread.model`, `thread.id`). HMAC-SHA256 over the raw body, verified by `ingest_thread_webhook` before any state change. The sidecar’s database URL is its own. A test that points the sidecar at Statera’s Postgres must fail the job. `checkBridgeCall` is in front of every `/json/2` write from a principal tagged `pons`.
6. **Admission.** A port is published to the LGPL repo only when the differential set is green, `proof/check.sh` is green on the new obligation files (zero `sorry`), and the image scan reports no critical advisory. A green differential is behavioral evidence for the fixture set, not a proof that every input matches. The Lean file records the properties that were actually proved (usually the bridge gate and the closed-subset invariants), and the report says which is which.

CI runs on every addon the factory queue names. It does not run on a proprietary dump, and it does not fetch Enterprise addons. The container image is built from the public git tag, not from an odoo.com appliance.

## 11. Sources

Fetched or read as public Community source or official docs on 2026-12-07, unless the row says the fact is a directory listing or a byte-size check.

1. <https://www.odoo.com/documentation/19.0/developer/reference/external_api.html>
2. <https://www.odoo.com/documentation/20.0/developer/reference/external_api.html>
3. <https://www.odoo.com/documentation/19.0/developer/reference/backend/security.html>
4. <https://www.odoo.com/documentation/20.0/developer/reference/backend/security.html>
5. <https://www.odoo.com/documentation/19.0/developer/reference/backend/orm.html>
6. <https://www.odoo.com/documentation/19.0/developer/reference/backend/module.html>
7. <https://www.odoo.com/documentation/19.0/developer/reference/user_interface/view_architectures.html>
8. <https://www.odoo.com/documentation/19.0/developer/tutorials/server_framework_101/12_inheritance.html>
9. <https://www.odoo.com/documentation/19.0/developer/reference/frontend/assets.html>
10. <https://www.odoo.com/documentation/19.0/developer/reference/frontend/framework_overview.html>
11. <https://www.odoo.com/documentation/19.0/developer/reference/backend/reports.html>
12. <https://www.odoo.com/documentation/19.0/contributing/development/coding_guidelines.html>
13. <https://github.com/odoo/odoo/blob/18.0/odoo/release.py>
14. <https://github.com/odoo/odoo/blob/19.0/odoo/release.py>
15. <https://github.com/odoo/odoo/blob/20.0/odoo/release.py>
16. <https://github.com/odoo/odoo/blob/18.0/odoo/__init__.py>
17. <https://github.com/odoo/odoo/blob/18.0/odoo/sql_db.py>
18. <https://github.com/odoo/odoo/blob/18.0/odoo/models.py>
19. <https://github.com/odoo/odoo/blob/18.0/odoo/fields.py>
20. <https://github.com/odoo/odoo/blob/18.0/odoo/osv/expression.py>
21. <https://github.com/odoo/odoo/blob/19.0/odoo/orm/domains.py>
22. <https://github.com/odoo/odoo/blob/20.0/odoo/orm/domains.py>
23. <https://github.com/odoo/odoo/blob/19.0/odoo/orm/model_classes.py>
24. <https://github.com/odoo/odoo/blob/19.0/odoo/orm/table_objects.py>
25. <https://github.com/odoo/odoo/blob/19.0/odoo/orm/decorators.py>
26. <https://github.com/odoo/odoo/blob/20.0/odoo/orm/decorators.py>
27. <https://github.com/odoo/odoo/blob/19.0/odoo/orm/fields.py>
28. <https://github.com/odoo/odoo/blob/19.0/odoo/orm/fields_selection.py>
29. <https://github.com/odoo/odoo/blob/20.0/odoo/orm/fields_selection.py>
30. <https://github.com/odoo/odoo/blob/19.0/addons/rpc/controllers/json2.py>
31. <https://github.com/odoo/odoo/blob/20.0/addons/rpc/controllers/json2.py>
32. <https://github.com/odoo/odoo/blob/19.0/odoo/addons/base/models/ir_rule.py>
33. <https://github.com/odoo/odoo/blob/20.0/odoo/addons/base/models/ir_access.py>
34. <https://github.com/odoo/odoo/blob/20.0/odoo/orm/models.py>
35. <https://github.com/odoo/odoo/blob/20.0/odoo/addons/base/models/ir_ui_view.py>
36. <https://github.com/odoo/odoo/blob/19.0/addons/account/security/ir.model.access.csv>
37. <https://github.com/odoo/odoo/blob/20.0/addons/account/security/ir.access.csv>
38. <https://github.com/odoo/odoo/blob/19.0/odoo/addons/base/rng/common.rng>
39. <https://github.com/odoo/odoo/blob/20.0/addons/web/__manifest__.py>
40. <https://github.com/odoo/odoo/blob/18.0/addons/web/static/lib/owl/owl.js>
41. <https://github.com/odoo/odoo/blob/19.0/addons/web/static/lib/owl/owl.js>
42. <https://github.com/odoo/odoo/blob/20.0/addons/web/static/lib/owl/owl.js>
43. <https://github.com/odoo/odoo/pull/175783>
44. <https://github.com/odoo/odoo/issues/2693>
45. <https://www.postgresql.org/docs/current/transaction-iso.html> (cited by the Odoo external-API page for the one-call transaction rule)

`odoo/service/db.py` was checked by HTTP status: present on 18.0 and 19.0, absent on 20.0. The `odoo/orm/` directory listing and the absence of `odoo/osv/` on 20.0 come from the GitHub contents API for those branches. The 655-manifest counts come from a local sparse checkout of `0a8eb4c7`, not from a second-hand blog.

Local project files this spec is consistent with, and does not treat as Odoo evidence: `crates/statera-store/src/pons.rs`, `crates/statera-core/src/connectors.rs` (`ThreadWebhookEvent`), `proof/BridgeSafety.lean`.
