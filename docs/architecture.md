# How it works

## A booking

Every booking is one order: it happens as a whole or not at all, also inside the order of another
module.

1. The caller's right is checked with the caller's own identity: `create` on `stock:Movement` lets
   someone take things out, on `stock:Loan` keep the stock, on `stock:Settings` manage it.
2. The module's account holds the articles concerned, in the order of their ids. Two bookings of one
   article therefore run one after the other.
3. The booking is worked out in memory (`ops/logic/src/book.rs`) and written at once.
4. At the end of every order the hook `guardWrites` refuses quantities, movements, pieces, loans and
   counts that anyone but the module's account wrote.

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

- A posting of the value movements for bookkeeping
- Handing out what an invoice sold
- A task for loans that are overdue
- Counting pieces with an identifier
- `concerns` is kept as an id: the module's account cannot link to objects of modules it does not know

## Tests

`cargo test` in `ops/` runs the logic against a small in-memory kernel. After each test the levels and
open loans of every article must add up to its total, and the values of its movements to its value.
The module has not run on a kernel yet.
