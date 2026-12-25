# Operations

Call an operation with `POST /v1/modules/stock/ops/<name>`, or from module code with `call` in the
same order. Quantities are decimal text in the base unit of the article, with at most three decimals.
Amounts are `{"amount": "12.50", "currency": "EUR"}`. A day is `YYYY-MM-DD`; without `day` it is today
in the tenant's time zone.

| Operation | Parameters (? optional) | Answer | Profile |
|---|---|---|---|
| `track` | `article`, `tracking` (`quantity`, `value`), `serialized`?, `value`?, `group`?, `reason`? | `article`, `tracking` | `keeper` the first time, then `manager` |
| `receive` | `article`, `location`, `quantity`, `cost` or `unitCost`, `serials`?, `condition`?, `concerns`?, `reason`?, `day`?, `key`? | `movement`, `things` | `keeper` |
| `issue` | `article`, `location`, `quantity`, `things`?, `left`?, `concerns`?, `reason`?, `day`?, `key`? | `movements` | `user` |
| `transfer` | `article`, `from`, `to`, `quantity`, `things`?, `reason`?, `day`? | `movements` | `keeper` |
| `returnToSupplier` | `article`, `location`, `quantity`, `concerns`?, `reason`?, `day`?, `key`? | `movement` | `keeper` |
| `adjustCost` | `article`, `quantity`, `difference`, `concerns`?, `reason`?, `day`?, `key`? | `movement`, `kept`, `expensed` | `manager` |
| `setMinimum` | `article`, `location`, `minimum`? | `minimum` | `keeper` |
| `lend` | `person`, `thing` or `article` with `location` and `quantity`, `dueOn`?, `day`? | `loan` | `keeper` |
| `takeBack` | `loan`, `location`, `quantity`?, `condition`?, `day`? | `outstanding` | `keeper` |
| `writeOff` | `loan`, `reason`, `quantity`?, `day`? | `outstanding` | `keeper` |
| `setLendable` | `article` or `thing`, `lendable` (`true`, `false`) | `lendable` | `keeper` |
| `addThing` | `object` or `name`, `identifier`?, `condition`?, `acquiredOn`?, `cost`?, `location`? | `thing` | `keeper` or `inventory` |
| `describeThing` | `thing`, `identifier`?, `condition`?, `acquiredOn`?, `cost`?, `name`? | `thing` | `keeper` |
| `moveThing` | `thing`, `location`, `reason`?, `day`? | `movement` | `keeper` |
| `retire` | `thing`, `reason`, `day`? | `movement` | `keeper` |
| `recoverThing` | `thing`, `location`, `reason`, `day`? | `movement` | `keeper` |
| `removeThing` | `thing` | `deleted` | `keeper` |
| `releaseForSale` | `thing`, `reason`, `day`? | `thing` | `keeper` |
| `handOver` | `concerns`, `lines` (`[{article, quantity}]`), `now`?, `location`?, `day`?, `key`? | `handOver`, `open`, `onlyUsed` | see below; with `now` always `user` |
| `handOut` | `line`, `location`, `quantity`?, `things`?, `day`? | `open` | `user` |
| `cancelHandOver` | `concerns` | `cancelled` | see below |
| `startCount` | `location`, `day`? | `count`, `lines` | `keeper` |
| `countLine` | `line`, `counted` or, for a single thing, `present` | `difference` or `present` | `keeper` |
| `countThing` | `count`, `thing` | `line` | `keeper` |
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
- **`onlyUsed`** names articles kept with identifiers of which only pieces are left that were lent before.
  They are sold only after `releaseForSale`. Whoever only asks sees the articles they named themselves.
- **`addThing`** takes an object of another module, such as a vehicle, into the inventory, or a new thing
  that belongs to no article. The caller must be able to read the object. Without `location` the thing is
  listed by the filter `@stock:withoutPlace`. Pieces of an article come in with `receive`.
- **`removeThing`** takes back a mistake. It works as long as nothing was booked for the thing: a thing
  with a name of its own is deleted, an object of another module loses only its entry. If the thing
  carries parts of other modules the caller can see, it is refused (`stock.thing_has_parts`). Another module
  that must keep its part at a named thing refuses in its own hook on deleting.
- **Things of another module**: whoever moves, lends, retires or describes one, or marks, releases or
  removes it, must be able to read the object there, not only its entry; a `manager` need not. Taking it back and booking a
  count need no more than `keeper`.
- **Lending** needs the mark set by `setLendable`: at the article, at its base article for all variants,
  or at a thing without an article. What is sold as well (`catalog:Product`) is lent only piece by piece.
- **`countThing`** adds a thing that stands at the location although the list does not name it. Booking the
  count moves it there, also when it was thought to be gone. A thing booked after it was counted stays as
  that booking left it.
- **A set** is taken out by its parts, or not at all when one is missing. Parts without stock, such as
  services, are passed over.
- Corrections worth more than `correctionLimit` of the settings need the profile `manager`. As long as
  no `stock:Settings` with a limit exists, there is none.

The named filter `@stock:belowMinimum` holds for a `stock:Level` below its minimum. A module that
requires `stock` can bind a hook to entering and leaving it.

The profile `inventory` is for a module that binds accounting to the stock: it takes things into the
inventory and reads things and movements, nothing else.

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
| `stock.thing_not_there` | 409 | the thing is lent, gone or elsewhere |
| `stock.already_added` | 409 | the object is in the inventory already |
| `stock.not_a_thing` | 409 | an article, a person, an object of the stock, or an entry with values of its own is to be attached |
| `stock.thing_has_history` | 409 | something was booked for the thing; retire it |
| `stock.thing_has_parts` | 409 | another module has attached something to a named thing that is to be removed |
| `stock.thing_not_readable` | 422 | the thing belongs to another module, where the caller may not read it |
| `stock.not_gone` | 409 | a thing to be recovered is not gone |
| `stock.not_serialized` | 409 | the article of a thing to be recovered is now kept by quantity |
| `stock.not_lendable` | 409 | the article or thing is not marked as something to lend |
| `stock.needs_identifiers` | 409 | a quantity of an article that is sold as well is to be lent |
| `stock.was_lent` | 409 | a piece to be handed out as sold was lent before |
| `stock.not_to_release` | 409 | the thing was never lent, or is not on hand |
| `stock.set_with_things` | 409 | a part of the set is kept by identifiers |
| `stock.not_outstanding` | 409 | more is to come back than is outstanding |
| `stock.key_used` | 409 | the key belongs to another kind of booking |
| `stock.not_to_hand_out` | 409 | less is still to be handed out (`open`) |
| `stock.count_booked` | 409 | the count is booked |
| `stock.count_open` | 409 | a count of this location is still open |
| `stock.count_outdated` | 409 | the stock was corrected, or too much taken out, since a line was counted (`line`) |
| `stock.person_has_loans` | 409 | a person is to be deleted who still has something of the stock |
| `stock.count_too_large` | 422 | more than 100 articles and things in one count |
| `stock.written_by_module` | 409 | something other than the module writes its data |
