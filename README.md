# i3cm-stock

The `stock` module of [i3cm](https://github.com/i3cm-org/i3cm-base): what a business has on its
shelves and who has the rest.

- **Quantities** per article and location, with a minimum, kept with or without their value.
- **An inventory** of single things, such as devices, keys and furniture, and of objects that other modules
  keep, such as a vehicle: where each one is and who has it.
- **Loans** to people, of one thing or of a quantity, for what is marked as something to lend. What was lent
  is no longer sold as new.
- **Stocktaking** by location.

Articles come from the module `catalog`. Purchasing, invoices and bookkeeping are modules of their own.

**Under construction.** Nothing has been released. Types, operations and errors will still change.

## Documentation

- [Operations](docs/operations.md): what the module offers, with parameters and errors
- [How it works](docs/architecture.md): how a booking runs and how values are reckoned

## License

Apache License 2.0, see [LICENSE](LICENSE).
