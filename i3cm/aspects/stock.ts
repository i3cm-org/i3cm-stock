import { aspect } from "@i3cm/lib";

/** What lies where: by location and article. */
export const levels = aspect("levels", {
  entry: { type: "stock:Location" },
  nodes: {
    "stock:Location": {
      attributes: { name: "name", active: "active" },
      tabs: { levels: { path: "levels", columns: { quantity: "quantity", minimum: "minimum", below: "below" } } },
    },
  },
});

/** What falls short of its minimum. */
export const shortages = aspect("shortages", {
  entry: { type: "stock:Level", where: "@belowMinimum" },
  nodes: { "stock:Level": { attributes: { quantity: "quantity", minimum: "minimum" }, tabs: { location: { path: "location" } } } },
});

/** Articles kept in stock, with their totals. */
export const items = aspect("items", {
  entry: { type: "stock:Item", groupBy: ["tracking"] },
  nodes: {
    "stock:Item": {
      attributes: { quantity: "quantity", value: "value" },
      tabs: {
        levels: { path: "levels", columns: { quantity: "quantity", minimum: "minimum" } },
        movements: { path: "movements", columns: { day: "day", kind: "kind", quantity: "quantity", value: "value" } },
      },
    },
  },
});

/** The inventory: single things, by where they stand. */
export const things = aspect("things", {
  entry: { type: "stock:Thing", groupBy: ["state"] },
  nodes: {
    "stock:Thing": {
      attributes: { identifier: "identifier", name: "name", state: "state", condition: "condition", acquiredOn: "acquiredOn", goneOn: "goneOn" },
      tabs: { location: { path: "location" }, movements: { path: "movements", columns: { day: "day", kind: "kind" } } },
    },
  },
});

/** Things nobody has said a place for: a list to be worked off. */
export const withoutPlace = aspect("withoutPlace", {
  entry: { type: "stock:Thing", where: "@withoutPlace" },
  nodes: { "stock:Thing": { attributes: { identifier: "identifier", name: "name", acquiredOn: "acquiredOn" } } },
});

/** Things that were lent before, and whether they may be sold. */
export const used = aspect("used", {
  entry: { type: "stock:Used", groupBy: ["released"] },
  nodes: { "stock:Used": { attributes: { since: "since", released: "released", releasedOn: "releasedOn", releaseReason: "releaseReason" } } },
});

/** Articles and things that may be lent. */
export const lendables = aspect("lendables", {
  entry: { type: "stock:Lendable" },
  nodes: { "stock:Lendable": { attributes: {} } },
});

/** What is handed out and still outstanding, by the day it is due. */
export const loans = aspect("loans", {
  entry: { type: "stock:Loan", groupBy: ["dueOn.toString().substring(0, 7)"], where: "@openLoans" },
  nodes: {
    "stock:Loan": {
      attributes: { quantity: "quantity", returned: "returned", lost: "lost", lentOn: "lentOn", dueOn: "dueOn" },
      tabs: { person: { path: "person" }, thing: { path: "thing" } },
    },
  },
});

/** Stocktakings. */
export const counts = aspect("counts", {
  entry: { type: "stock:Count", groupBy: ["state"] },
  nodes: {
    "stock:Count": {
      attributes: { day: "day", state: "state" },
      tabs: { lines: { path: "lines", columns: { counted: "counted", difference: "difference" } }, location: { path: "location" } },
    },
  },
});

/** All movements, by month and kind. */
export const movements = aspect("movements", {
  entry: { type: "stock:Movement", groupBy: ["day.toString().substring(0, 7)", "kind"] },
  nodes: {
    "stock:Movement": {
      attributes: { day: "day", kind: "kind", quantity: "quantity", value: "value", expensed: "expensed", reason: "reason" },
      tabs: { from: { path: "from" }, to: { path: "to" }, thing: { path: "thing" } },
    },
  },
});

/** Sold goods waiting to be handed out. */
export const handOvers = aspect("handOvers", {
  entry: { type: "stock:HandOver", where: "@toHandOut" },
  nodes: {
    "stock:HandOver": {
      attributes: { day: "day", state: "state" },
      tabs: { lines: { path: "lines", columns: { quantity: "quantity", handed: "handed" } } },
    },
  },
});
