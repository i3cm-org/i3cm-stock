# How it works

## A booking

Every booking is one order: it happens as a whole or not at all, also inside the order of another
module.

1. The caller's right is checked with the caller's own identity: `create` on `stock:Movement` lets
   someone take things out, on `stock:Loan` keep the stock, on `stock:Settings` manage it.
2. The module's account holds the articles concerned, in the order of their ids. Two bookings of one
   article therefore run one after the other.
3. The booking is worked out in memory (`ops/logic/src/book.rs`) and written at once.
4. Before every write the hook `guardWrites` refuses quantities, movements, pieces, loans, counts and
   hand-overs that anyone but the module's account writes, links, freezes or deletes, administrators
   included. Placing and moving objects between rooms runs no hooks in the kernel: do not give
   people the rights `place` and `remove` on these types.

## Quantities and values

- A `stock:Level` holds the quantity of an article at a location and never falls below zero.
- A `stock:Item` holds the totals of an article: all its levels and what is lent.
- The average cost is value divided by quantity over all locations. It is not stored. A receipt changes
  it, taking out does not. The last piece takes the rest of the value with it.
- What is found has the average cost; if nothing was left, the average cost when the stock ran out.
- When an invoice differs from the order, the share of what is still there changes the value and the
  rest is an expense.
- Pieces with an identifier carry their own cost and have no value in stock.

Quantities are integers in thousandths and amounts integers in cents while the module works with them.

## Not built yet

- Taking an article out of the stock-keeping again
- The value of sold goods that come back: `receive` takes the cost the caller names
- A task for loans that are overdue
- Counting pieces with an identifier

## References to other modules

`concerns` is an id as text, not a reference: the module does not depend on the modules that use it, and
its account needs no rights on their objects.

## Tests

`cargo test` in `ops/` runs the logic against a small in-memory kernel. After each test the levels and
open loans of every article must add up to its total, and the values of its movements to its value.
The module has also run on kernel 0.13.0-alpha.1 with a database, in a scenario with accounts of
different profiles and two people taking the last pieces at the same time. That run is not part of the
automatic checks yet.
