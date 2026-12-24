import type { ProfileDef, OperationDef, HookDef, CarrierDef, FilterDef } from "@i3cm/lib";

export const module = { name: "stock", requires: ["base", "catalog"], version: "0.1.0-alpha.1", minKernel: "0.13.0" };
/** `stock/loans` holds who has what, which not every reader of the stock sees. */
export const rooms: string[] = ["stock", "stock/loans"];

/**
 * Quantities, values and movements are written only by the module's account; the hook
 * `guardWrites` refuses every other writer. What a person may start is asked with `may`: `create`
 * on a movement lets someone take things out, on a loan keep the stock, on the settings manage it.
 */
export const profiles: ProfileDef[] = [
  { name: "reader", assign: "person", includes: ["catalog:reader"], rights: [
    { sign: "+", art: ["read"], types: ["stock:Location", "stock:Level", "stock:Movement", "stock:Unit", "stock:Count", "stock:CountLine"], room: "stock" },
    { sign: "+", art: ["read"], types: ["stock:Item"], room: "catalog" } ] },
  /** Takes things out. */
  { name: "user", assign: "person", includes: ["stock:reader"], rights: [
    { sign: "+", art: ["create"], types: ["stock:Movement"], room: "stock" } ] },
  /** Keeps the stock: receives, moves, hands out, takes back, counts. */
  { name: "keeper", assign: "person", includes: ["stock:user"], rights: [
    { sign: "+", art: ["write", "create"], types: ["stock:Location"], room: "stock" },
    { sign: "+", art: ["read", "create"], types: ["stock:Loan"], room: "stock/loans" },
    { sign: "+", art: ["read"], types: ["base:Person"], room: "root" } ] },
  /** Books corrections above the limit, changes of cost and how an article is kept. */
  { name: "manager", assign: "person", includes: ["stock:keeper"], rights: [
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Settings", "base:ModuleConfig"], room: "stock" } ] },
  { name: "system", assign: "account",
    selfService: "the module's account writes quantities, values, movements, units, loans and counts for callers the operations let in",
    rights: [
    { sign: "+", art: ["read"], types: ["catalog:Article", "catalog:SetItem"], room: "catalog" },
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Item"], room: "catalog" },
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Location", "stock:Level", "stock:Movement", "stock:Unit", "stock:Count", "stock:CountLine"], room: "stock" },
    { sign: "+", art: ["freeze"], types: ["stock:Movement", "stock:Count", "stock:CountLine"], room: "stock" },
    { sign: "+", art: ["read", "write", "create"], types: ["stock:Loan"], room: "stock/loans" },
    { sign: "+", art: ["freeze"], types: ["stock:Loan"], room: "stock/loans" },
    { sign: "+", art: ["read"], types: ["stock:Settings", "base:ModuleConfig"], room: "stock" } ] },
];
export const carriers: CarrierDef[] = [ { name: "system", profiles: ["system"] } ];
export const filters: Record<string, FilterDef> = {
  /** Entered when a level falls below its minimum, left when it is reached again. */
  belowMinimum: { type: "stock:Level", where: "below = true" },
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
  { name: "startCount", impersonates: ["system"] },
  { name: "countLine", impersonates: ["system"] },
  { name: "bookCount", impersonates: ["system"] },
  { name: "guardWrites", hookOnly: true },
];
/** Only the module's account writes these types, whoever starts the order. */
export const hooks: HookDef[] = [
  { type: "stock:Item", phase: "transaction", op: "guardWrites" },
  { type: "stock:Level", phase: "transaction", op: "guardWrites" },
  { type: "stock:Movement", phase: "transaction", op: "guardWrites" },
  { type: "stock:Unit", phase: "transaction", op: "guardWrites" },
  { type: "stock:Loan", phase: "transaction", op: "guardWrites" },
  { type: "stock:Count", phase: "transaction", op: "guardWrites" },
  { type: "stock:CountLine", phase: "transaction", op: "guardWrites" },
];
