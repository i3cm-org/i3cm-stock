import { ns, partOf, requiresAll, autoFreeze, indexed, searchable, unique, defaultView, iconWeight, Ref, Enum, LocalDate, Money, Decimal, Int } from "@i3cm/lib";
import { ModuleConfig, Person } from "@i3cm/base";
import { Article, Part } from "@i3cm/catalog";

/**
 * How an article is kept in stock. An article without it is not kept at all. `quantity` and
 * `value` are the totals over all locations and open loans; the average cost is their quotient and
 * is not stored, so no rounding error grows. Written only by the module's operations.
 */
@ns("stock") @requiresAll(Article, Part) @defaultView({ icon: "item.svg", views: ["stock:items"] }) @iconWeight(20)
export class Item {
  /** `quantity`: counted only, purchases are expensed. `value`: counted and valued. */
  @indexed tracking!: Enum<"quantity" | "value">;
  /** Every piece has an identifier and is a `Unit`. */
  @indexed serialized!: boolean;
  quantity!: Decimal<18, 3>;
  value?: Money;
  /** The average cost of one base unit when the stock last ran out; what is found then has it. */
  lastCost?: Decimal<18, 4>;
  /** How often the article was booked; keeps the names of new objects apart within one order. */
  bookings!: Int;
}

/** A place where things are kept, possibly inside another one. */
@ns("stock") @defaultView({ icon: "location.svg", views: ["stock:levels"] }) @iconWeight(40)
export class Location {
  @indexed @searchable name!: string;
  @indexed active!: boolean;
  inside?: Ref<Location, "places">;
}

/** How much of an article lies at a location; one per pair. Never negative. */
@ns("stock") @defaultView({ icon: "level.svg", views: ["stock:shortages"] }) @iconWeight(30)
export class Level {
  /** Item and location id; keeps the pair unique. */
  @unique @indexed pair!: string;
  quantity!: Decimal<18, 3>;
  minimum?: Decimal<18, 3>;
  /** Whether the quantity is below the minimum; kept by the module for `@belowMinimum`. */
  @indexed below!: boolean;
  /** How often the quantity was corrected; a count taken before a correction is out of date. */
  corrections!: Int;
  item!: Ref<Item, "levels">;
  location!: Ref<Location, "levels">;
}

/** One movement of stock. Frozen when created; a mistake is corrected with a further movement. */
@ns("stock") @autoFreeze @defaultView({ icon: "movement.svg", views: ["stock:movements"] }) @iconWeight(20)
export class Movement {
  @indexed kind!: Enum<"receipt" | "issue" | "transfer" | "return" | "lend" | "back" | "found" | "lost" | "cost">;
  @indexed day!: LocalDate;
  /** In the article's base unit, never negative; 0 for a change of cost. */
  quantity!: Decimal<18, 3>;
  /** By how much the value of the stock changed; none for articles that are only counted. */
  value?: Money;
  /** For a change of cost: the part that belongs to pieces no longer in stock. */
  expensed?: Money;
  reason?: string;
  /** Id of what it was for: a project, a customer, an invoice, a goods receipt. */
  @indexed concerns?: string;
  /** Id of the account that asked for it; the module's own account writes the movement. */
  @indexed by?: string;
  /** The caller's key against booking twice. */
  @unique @indexed key?: string;
  item!: Ref<Item, "movements">;
  from?: Ref<Location, "outgoing">;
  to?: Ref<Location, "incoming">;
  unit?: Ref<Unit, "movements">;
}

/** A single piece with an identity of its own. It is retired, not deleted. */
@ns("stock") @defaultView({ icon: "unit.svg", views: ["stock:units"] }) @iconWeight(40)
export class Unit {
  @unique @indexed @searchable identifier!: string;
  @indexed state!: Enum<"available" | "lent" | "gone">;
  condition?: string;
  @indexed acquiredOn?: LocalDate;
  /** What it cost; for depreciation, which belongs to accounting. */
  cost?: Money;
  @indexed goneOn?: LocalDate;
  goneReason?: string;
  item!: Ref<Item, "units">;
  location?: Ref<Location, "units">;
}

/** Something handed out to a person: one unit, or a quantity that is to come back. */
@ns("stock") @defaultView({ icon: "loan.svg", views: ["stock:loans"] }) @iconWeight(40)
export class Loan {
  quantity!: Decimal<18, 3>;
  returned!: Decimal<18, 3>;
  lost!: Decimal<18, 3>;
  @indexed lentOn!: LocalDate;
  @indexed dueOn?: LocalDate;
  /** Set once nothing is outstanding. */
  @indexed closedOn?: LocalDate;
  /** Optional, so that a closed loan can outlive the person. */
  person?: Ref<Person, "stockLoans">;
  item!: Ref<Item, "loans">;
  unit?: Ref<Unit, "loans">;
}

/** Goods sold that are still to be handed out, for an object such as an invoice. */
@ns("stock") @defaultView({ icon: "hand-over.svg", views: ["stock:handOvers"] }) @iconWeight(40)
export class HandOver {
  @indexed day!: LocalDate;
  /** Id of what it is for. */
  @indexed concerns!: string;
  @indexed state!: Enum<"open" | "done" | "cancelled">;
  /** The caller's key against asking twice. */
  @unique @indexed key?: string;
}

/** One article to be handed out, sets already taken apart. */
@ns("stock") @defaultView({ icon: "hand-over.svg" }) @iconWeight(10)
export class HandOverLine {
  @partOf handOver!: Ref<HandOver, "lines">;
  item!: Ref<Item, "handOverLines">;
  quantity!: Decimal<18, 3>;
  handed!: Decimal<18, 3>;
}

/** A stocktaking at one location. Frozen when booked. */
@ns("stock") @defaultView({ icon: "count.svg", views: ["stock:counts"] }) @iconWeight(30)
export class Count {
  @indexed day!: LocalDate;
  @indexed state!: Enum<"open" | "booked">;
  location!: Ref<Location, "counts">;
}

/** One counted article. The difference is taken against the stock at the moment of counting. */
@ns("stock") @defaultView({ icon: "count.svg" }) @iconWeight(10)
export class CountLine {
  @partOf count!: Ref<Count, "lines">;
  item!: Ref<Item, "countLines">;
  /** What the stock said when the line was counted. */
  expected?: Decimal<18, 3>;
  counted?: Decimal<18, 3>;
  /** The corrections of the level when the line was counted. */
  corrections?: Int;
  difference?: Decimal<18, 3>;
}

/** The module's settings in the tenant. */
@ns("stock")
export class Settings extends ModuleConfig {
  /** Corrections worth more than this are booked only by a manager; without it there is no limit. */
  correctionLimit?: Money;
}
