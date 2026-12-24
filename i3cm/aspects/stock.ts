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

/** Pieces with an identifier. */
export const units = aspect("units", {
  entry: { type: "stock:Unit", groupBy: ["state"] },
  nodes: {
    "stock:Unit": {
      attributes: { identifier: "identifier", state: "state", condition: "condition", acquiredOn: "acquiredOn", goneOn: "goneOn" },
      tabs: { location: { path: "location" }, movements: { path: "movements", columns: { day: "day", kind: "kind" } } },
    },
  },
});

/** What is handed out and still outstanding, by the day it is due. */
export const loans = aspect("loans", {
  entry: { type: "stock:Loan", groupBy: ["dueOn.toString().substring(0, 7)"], where: "@openLoans" },
  nodes: {
    "stock:Loan": {
      attributes: { quantity: "quantity", returned: "returned", lost: "lost", lentOn: "lentOn", dueOn: "dueOn" },
      tabs: { person: { path: "person" }, unit: { path: "unit" } },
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
      tabs: { from: { path: "from" }, to: { path: "to" }, unit: { path: "unit" } },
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
