# Agent instructions

Task-specific guidance lives in [`docs/agents/`](docs/agents/README.md). Read
only the guide relevant to the task at hand. For Telegram channel posts, follow
[`docs/agents/telegram-posting.md`](docs/agents/telegram-posting.md).

## Напоминание (6 декабря 2026)

Пользователь просит на будущее:

- довести отправку газа до полной автоматики: если газа на temp wallet не хватает, автоматически запрашивать у основного кошелька (treasury) ровно нужное количество и отправлять его;
- учесть проблемы, которые уже были: Solana rent-exempt minimum и создание ATA для Intents-депозита, а также TON seqno mismatch (`exitcode=33`);
- пересмотреть архитектуру NEAR Intents: должен ли Intents переводить деньги сначала на временный кошелёк или сразу получателю;
- починить финализацию сделки после успешного payout, чтобы backend не реплеил старую TON-транзакцию.

Сейчас это не делать. Подробности: `docs/issues/2026-12-06-solana-gas-reserve.md`. Агент должен напомнить пользователю об этих задачах после завершения текущей работы.

## Working rules

- Commit in small, logical steps while working. Do not leave a finished change
  uncommitted.
- Push to `master` at the end of the work. Do not create a side branch unless
  the user asks for one.
- Before finishing, run the project checks and make sure they are green:
  - backend: `cargo fmt --check`, `cargo check`, `cargo test --all-features`;
  - frontend (when touched): `pnpm run check`, `pnpm run test:unit`,
    `pnpm run build`;
  - e2e (when relevant): `pnpm run test:e2e`.
  If the host cannot run a suite (for example, missing Chromium libraries),
  report the exact blocker and do not call the work green.
- Update `docs/` and `backend/src/server/openapi.rs` when behavior or the API
  surface changes.
