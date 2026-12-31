# Vendored Solidity dependencies

Foundry compiles the contracts from local sources instead of `node_modules`, so
the EVM contract workflow needs no Node.js or npm install.

- `openzeppelin/contracts`: minimal import closure of
  [OpenZeppelin Contracts v5.4.0](https://github.com/OpenZeppelin/openzeppelin-contracts/tree/v5.4.0)
  (MIT, see `openzeppelin/LICENSE`).
- `safe-contracts/contracts`: minimal import closure of
  [Safe Smart Account v1.4.1](https://github.com/safe-global/safe-smart-account/tree/v1.4.1)
  (LGPL-3.0, see `safe-contracts/LICENSE`).

`foundry.toml` maps `@openzeppelin/` and `@safe-global/safe-contracts/` to these
directories. Only files transitively imported by `src/`, `test/` and `script/`
are included.
