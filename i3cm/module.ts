import type { ProfileDef, OperationDef, HookDef, CarrierDef, FilterDef } from "@i3cm/lib";

export const module = { name: "stock", requires: ["base", "catalog"], version: "0.1.0-alpha.1", minKernel: "0.13.0-beta.1" };
/** `stock/loans` holds who has what, which not every reader of the stock sees. */
export const rooms: string[] = ["stock", "stock/loans"];

/**
 * Quantities, values and movements are written only by the module's account; the hook
 * `guardWrites` refuses every other writer. What a person may start is asked with `may`: `create`
 * on a movement lets someone take things out, on a loan keep the stock, on the settings manage it.
 */
export const profiles: ProfileDef[] = [
  { name: "reader", assign: "person", includes: ["catalog:reader"], rights: [
    { sign: "+", art: ["read"], types: ["stock:Location", "stock:Level", "stock:Movement", "stock:Count", "stock:CountLine", "stock:HandOver", "stock:HandOverLine"], room: "stock" },
    { sign: "+", art: ["read"], types: ["stock:Item"], room: "catalog" },
    { sign: "+", art: ["read"], types: ["stock:Thing", "stock:Lendable", "stock:Used"], room: "root" } ] },
  /** Takes things out. */
  { name: "user", assign: "person", includes: ["stock:reader"], rights: [
    { sign: "+", art: ["create"], types: ["stock:Movement"], room: "stock" } ] },
  /** Keeps the stock: receives, moves, hands out, takes back, counts. */
  { name: "keeper", assign: "person", includes: ["stock:user"], rights: [
    { sign: "+", art: ["write", "create"], types: ["stock:Location"], room: "stock" },
    { sign: "+", art: ["read", "create"], types: ["stock:Loan"], room: "stock/loans" },
    { sign: "+", art: ["create"], types: ["stock:Thing"], room: "root" },
    { sign: "+", art: ["read"], types: ["base:Person"], room: "root" } ] },
  /** Books corrections above the limit, changes of cost and how an article is kept. */
  { name: "manager", assign: "person", includes: ["stock:keeper"], rights: [
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Settings", "base:ModuleConfig"], room: "stock" } ] },
  /** For a module that binds accounting to the stock: takes things into the inventory, reads movements. */
  { name: "inventory", assign: "account", rights: [
    { sign: "+", art: ["read", "create"], types: ["stock:Thing"], room: "root" },
    { sign: "+", art: ["read"], types: ["stock:Used"], room: "root" },
    { sign: "+", art: ["read"], types: ["stock:Movement"], room: "stock" },
    { sign: "+", art: ["read"], types: ["stock:Item"], room: "catalog" } ] },
  { name: "system", assign: "account",
    selfService: "the module's account writes quantities, values, movements, things, loans and counts for callers the operations let in",
    rights: [
    { sign: "+", art: ["read"], types: ["catalog:Article", "catalog:Part", "catalog:Product", "catalog:SetItem"], room: "catalog" },
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Item"], room: "catalog" },
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Location", "stock:Level", "stock:Movement", "stock:Count", "stock:CountLine", "stock:HandOver", "stock:HandOverLine"], room: "stock" },
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["stock:Thing", "stock:Lendable", "stock:Used"], room: "root" },
    { sign: "+", art: ["freeze"], types: ["stock:Movement", "stock:Count", "stock:CountLine"], room: "stock" },
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Loan"], room: "stock/loans" },
    { sign: "+", art: ["read"], types: ["base:Person"], room: "root" },
    { sign: "+", art: ["read"], types: ["stock:Settings", "base:ModuleConfig"], room: "stock" } ] },
];
export const carriers: CarrierDef[] = [ { name: "system", profiles: ["system"] } ];
export const filters: Record<string, FilterDef> = {
  /** Entered when a level falls below its minimum, left when it is reached again. */
  belowMinimum: { type: "stock:Level", where: "below = true" },
  /** Sold goods waiting to be handed out. */
  toHandOut: { type: "stock:HandOver", where: "state = 'open'" },
  /** Things nobody has said a place for. */
  withoutPlace: { type: "stock:Thing", where: "state = 'available' and location.empty()" },
  /** Loans with something outstanding. */
  openLoans: { type: "stock:Loan", where: "closedOn.empty()" },
};
/** See docs/operations.md. Quantities are decimal text in the article's base unit. */
export const operations: OperationDef[] = [
  { name: "track", impersonates: ["system"] },
  { name: "receive", impersonates: ["system"] },
  { name: "issue", impersonates: ["system"] },
  { name: "transfer", impersonates: ["system"] },
  { name: "returnToSupplier", impersonates: ["system"] },
  { name: "adjustCost", impersonates: ["system"] },
  { name: "setMinimum", impersonates: ["system"] },
  { name: "lend", impersonates: ["system"] },
  { name: "takeBack", impersonates: ["system"] },
  { name: "writeOff", impersonates: ["system"] },
  { name: "retire", impersonates: ["system"] },
  { name: "addThing", impersonates: ["system"] },
  { name: "removeThing", impersonates: ["system"] },
  { name: "describeThing", impersonates: ["system"] },
  { name: "moveThing", impersonates: ["system"] },
  { name: "recoverThing", impersonates: ["system"] },
  { name: "setLendable", impersonates: ["system"] },
  { name: "releaseForSale", impersonates: ["system"] },
  { name: "handOver", impersonates: ["system"] },
  { name: "handOut", impersonates: ["system"] },
  { name: "cancelHandOver", impersonates: ["system"] },
  { name: "startCount", impersonates: ["system"] },
  { name: "countLine", impersonates: ["system"] },
  { name: "countThing", impersonates: ["system"] },
  { name: "bookCount", impersonates: ["system"] },
  { name: "guardWrites", impersonates: ["system"], hookOnly: true },
  { name: "guardPerson", impersonates: ["system"], hookOnly: true },
  { name: "releasePerson", impersonates: ["system"], hookOnly: true },
];
/**
 * Only the module's account writes these types and links their own ends, whoever starts the order.
 * The hooks look at each operation, not at the end of the order: an article is also an object of the
 * catalogue, and other modules may link to a movement in the order that makes it. One write is the
 * caller's own: a new, plain `stock:Thing` attached to an object the module cannot read (`addThing`).
 */
export const hooks: HookDef[] = [
  { type: "stock:Item", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Item", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Item", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "link", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "unlink", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "link", end: "location", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "unlink", end: "location", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "link", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "unlink", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "link", end: "location", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "unlink", end: "location", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "link", end: "person", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "unlink", end: "person", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "link", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "unlink", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "link", end: "thing", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "unlink", end: "thing", phase: "before", op: "guardWrites" },
  { type: "stock:HandOver", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:HandOver", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:HandOver", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "link", end: "handOver", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "unlink", end: "handOver", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "link", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "unlink", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Count", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Count", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Count", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Count", on: "link", end: "location", phase: "before", op: "guardWrites" },
  { type: "stock:Count", on: "unlink", end: "location", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "link", end: "count", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "unlink", end: "count", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "link", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "unlink", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "link", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "unlink", end: "item", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "link", end: "from", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "unlink", end: "from", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "link", end: "to", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "unlink", end: "to", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "link", end: "thing", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "unlink", end: "thing", phase: "before", op: "guardWrites" },
  { type: "stock:Item", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Level", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Movement", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Thing", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:HandOver", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:HandOverLine", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Count", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Lendable", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Lendable", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Lendable", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Lendable", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Used", on: "create", phase: "before", op: "guardWrites" },
  { type: "stock:Used", on: "update", phase: "before", op: "guardWrites" },
  { type: "stock:Used", on: "delete", phase: "before", op: "guardWrites" },
  { type: "stock:Used", on: "freeze", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "link", end: "from", phase: "before", op: "guardWrites" },
  { type: "stock:Loan", on: "unlink", end: "from", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "link", end: "thing", phase: "before", op: "guardWrites" },
  { type: "stock:CountLine", on: "unlink", end: "thing", phase: "before", op: "guardWrites" },
  /** Whoever still has something of ours is not deleted. */
  { type: "base:Person", on: "delete", phase: "before", op: "guardPerson" },
  /** Their closed loans let go of them, or the kernel would refuse. */
  { type: "base:Person", on: "delete", phase: "after", op: "releasePerson" },
];
