# Operations

Call an operation with `POST /v1/modules/stock/ops/<name>`, or from module code with `call` in the
same order. Quantities are decimal text in the base unit of the article, with at most three decimals.
Amounts are `{"amount": "12.50", "currency": "EUR"}`. A day is `YYYY-MM-DD`; without `day` it is today
in the tenant's time zone.

| Operation | Parameters (? optional) | Answer | Profile |
|---|---|---|---|
| `track` | `article`, `tracking` (`quantity`, `value`), `serialized`?, `value`?, `reason`? | `article`, `tracking` | `keeper` the first time, then `manager` |
| `receive` | `article`, `location`, `quantity`, `cost` or `unitCost`, `serials`?, `condition`?, `concerns`?, `reason`?, `day`?, `key`? | `movement`, `units` | `keeper` |
| `issue` | `article`, `location`, `quantity`, `units`?, `left`?, `concerns`?, `reason`?, `day`?, `key`? | `movements` | `user` |
| `transfer` | `article`, `from`, `to`, `quantity`, `units`?, `reason`?, `day`? | `movements` | `keeper` |
| `returnToSupplier` | `article`, `location`, `quantity`, `concerns`?, `reason`?, `day`?, `key`? | `movement` | `keeper` |
| `adjustCost` | `article`, `quantity`, `difference`, `concerns`?, `reason`?, `day`?, `key`? | `movement`, `kept`, `expensed` | `manager` |
| `setMinimum` | `article`, `location`, `minimum`? | `minimum` | `keeper` |
| `lend` | `article`, `location`, `person`, `quantity` or `unit`, `dueOn`?, `day`? | `loan` | `keeper` |
| `takeBack` | `loan`, `location`, `quantity`?, `condition`?, `day`? | `outstanding` | `keeper` |
| `writeOff` | `loan`, `reason`, `quantity`?, `day`? | `outstanding` | `keeper` |
| `retire` | `unit`, `reason`, `day`? | `movement` | `keeper` |
| `handOver` | `concerns`, `lines` (`[{article, quantity}]`), `now`?, `location`?, `day`?, `key`? | `handOver`, `open` | see below; with `now` always `user` |
| `handOut` | `line`, `location`, `quantity`?, `units`?, `day`? | `open` | `user` |
| `cancelHandOver` | `concerns` | `cancelled` | see below |
| `startCount` | `location`, `day`? | `count`, `lines`, `skipped` | `keeper` |
| `countLine` | `line`, `counted` | `difference` | `keeper` |
| `bookCount` | `count`, `day`? | `corrected`, `notCounted` | `keeper` |

- **`cost`** is what the whole line cost. Prefer it to `unitCost`: 5 packs for 12.99 are 2.598 each.
- **`left`** says how much remains on the shelf afterwards. A difference to the stock is booked first,
  as `found` or `lost`.
- **`key`** protects against booking twice: a second call with the same key answers the movement booked
  before, with `"repeated": true` and without the other parts of the answer. A key used for another
  kind of booking is refused.
- **`concerns`** is the id of the object the movement is for. The caller must be able to read it. The
  movement keeps it as text, so other modules find their movements with a filter on `concerns`; `by`
  is the account that asked for the booking.
- **`handOver`** notes what was sold and is still to be handed out; `handOut` takes it out of the stock.
  With `now` what is there leaves at once and only the rest stays open. What is not kept in stock is
  passed over; if nothing is left, `handOver` is `null`. Without `now` it and `cancelHandOver` are for
  users of the stock and for whoever may make another object of the type of `concerns` where that lies,
  such as someone who writes invoices; the latter get no `open` in the answer.
- **A set** is taken out by its parts, or not at all when one is missing. Parts without stock, such as
  services, are passed over.
- Corrections worth more than `correctionLimit` of the settings need the profile `manager`. As long as
  no `stock:Settings` with a limit exists, there is none.

The named filter `@stock:belowMinimum` holds for a `stock:Level` below its minimum. A module that
requires `stock` can bind a hook to entering and leaving it.

## Errors

| Error | Status | When |
|---|---|---|
| `stock.bad_parameter` | 400 | a parameter is missing or not valid (`parameter`) |
| `stock.not_allowed` | 422 | the caller lacks the profile named in `profile` |
| `stock.over_limit` | 422 | a correction is worth more than the caller may book |
| `stock.not_kept` | 409 | the article is not kept in stock; use `track` |
| `stock.not_stockable` | 409 | a set, an article with variants, or one the catalogue does not mark as kept |
| `stock.serialized_value` | 422 | an article is to be kept with identifiers and with its value |
| `stock.not_empty` | 409 | identifiers are switched while something is in stock |
| `stock.not_valued` | 409 | the cost of an article kept without value is to change |
| `stock.other_currency` | 422 | the article is valued in another currency |
| `stock.not_enough` | 409 | less is there than wanted (`available`, `wanted`) |
| `stock.location_closed` | 409 | the location is no longer in use |
| `stock.unit_not_there` | 409 | the piece is lent, gone or elsewhere |
| `stock.set_with_units` | 409 | a part of the set is kept by identifiers |
| `stock.not_outstanding` | 409 | more is to come back than is outstanding |
| `stock.key_used` | 409 | the key belongs to another kind of booking |
| `stock.not_to_hand_out` | 409 | less is still to be handed out (`open`) |
| `stock.count_booked` | 409 | the count is booked |
| `stock.count_open` | 409 | a count of this location is still open |
| `stock.count_outdated` | 409 | the stock was corrected, or too much taken out, since a line was counted (`line`) |
| `stock.person_has_loans` | 409 | a person is to be deleted who still has something of the stock |
| `stock.count_too_large` | 422 | more than 100 articles at the location |
| `stock.written_by_module` | 409 | something other than the module writes its data |
