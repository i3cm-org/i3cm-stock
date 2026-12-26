# How it works

## A booking

Every booking is one order: it happens as a whole or not at all, also inside the order of another
module.

1. The caller's right is checked with the caller's own identity: `create` on `stock:Movement` lets
   someone take things out, on `stock:Loan` keep the stock, on `stock:Settings` manage it.
2. The module's account holds the articles concerned, and things without an article, in the order of
   their ids. Two bookings of one
   article therefore run one after the other.
3. The booking is worked out in memory (`ops/logic/src/book.rs`) and written at once.
4. Before every write the hook `guardWrites` refuses quantities, movements, things, loans, counts and
   hand-overs that anyone but the module's account writes, links, freezes or deletes, administrators
   included. Placing and moving objects between rooms runs no hooks in the kernel: do not give
   people the rights `place` and `remove` on these types.
5. One write is the caller's own. The module's account cannot read an object of another module, so
   `addThing` lets the caller attach the entry `stock:Thing`, and the hook accepts only a plain one.
   From then on the account reads the entry, not the rest of the object, and writes it alone.

## Quantities and values

- A `stock:Level` holds the quantity of an article at a location and never falls below zero.
- A `stock:Item` holds the totals of an article: all its levels and what is lent.
- The average cost is value divided by quantity over all locations. It is not stored. A receipt changes
  it, taking out does not. The last piece takes the rest of the value with it.
- What is found has the average cost; if nothing was left, the average cost when the stock ran out.
- When an invoice differs from the order, the share of what is still there changes the value and the
  rest is an expense.
- Pieces with an identifier name what they cost and have no value in stock; what they are worth is told
  by accounting.

Quantities are integers in thousandths and amounts integers in cents while the module works with them.

## Single things

- A `stock:Thing` says where a single thing is. It is a piece of an article, a thing with a name of its
  own, or an entry at an object of another module. Its state is `available`, `lent` or `gone`; available
  without a location means that nobody has said where it is.
- Whoever owns the object cannot delete it while it is in the inventory: the hook on deleting
  `stock:Thing` refuses, whatever rights the caller has. The same hook keeps it from being frozen. One
  limit: an object that is a part of a whole goes when its whole is deleted, because the kernel runs no
  hooks for the parts. Only a loan or a line of an open count that points at the thing stops that.
- A clone of an article or of an object of another module comes without stock and without an entry in
  the inventory. Levels, movements, loans, hand-overs and counts are not cloned, and
  neither is a piece of an article or a thing with a name of its own: new ones come in with `receive` and
  `addThing`.
- A person who still has something is not deleted. When a person goes, their closed loans stay without a
  name.
- `stock:Used` is attached the first time a thing is lent. It keeps the thing from being handed out as
  sold until someone releases it; lending it again ends the release.

## Not built yet

- Taking an article out of the stock-keeping again
- The value of sold goods that come back: `receive` takes the cost the caller names
- A task for loans that are overdue
- Counting all locations at once

## References to other modules

`concerns` is an id as text, not a reference: the module does not depend on the modules that use it, and
its account needs no rights on their objects.

## Tests

`cargo test` in `ops/` runs the logic against a small in-memory kernel. After each test the levels and
open loans of every article must add up to its total, and the values of its movements to its value.
The module has also run on kernel 0.13.0-beta.1 with a database, in a scenario with accounts of
different profiles and two people taking the last pieces at the same time. That run is not part of the
automatic checks yet.
