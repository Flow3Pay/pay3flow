# FlowAML

FlowAML — лёгкий API-сервис AML-оценки кошельков на Rust с хранением данных в PostgreSQL.
Он возвращает информационную оценку доверия от 1 до 10 для всех сетей OTC-кошельков
Pay3Flow: EVM-сети (`ethereum`, `optimism`, `bnb-smart-chain`, `gnosis`, `polygon-pos`,
`avalanche-c`, `arbitrum-one`, `base`, `sei`), а также `ton`, `near`, `everscale`,
`solana`, `tron`, `sui` и `aptos`.

Сервис не блокирует подключение или использование кошелька: оценка нужна только для
отображения в интерфейсе.

## Оценка

| Оценка | Рейтинг | Смысл |
| --- | --- | --- |
| 8–10 | `safe` | Чистый или проверенный кошелёк |
| 4–7 | `mistrust` | Есть факторы риска или адрес не внушает доверия |
| 1–3 | `danger` | Санкции, заморозка или серьёзные риск-метки |

Чем выше оценка, тем безопаснее кошелёк. Оценка `0` в Pay3Flow означает, что проверка
ещё не завершена; FlowAML всегда возвращает значение от 1 до 10.

Внутренний риск считается от 0 до 100 по максимальному весу найденных записей
(санкции, заморозки, метки) и эвристик; чистый неизвестный кошелёк получает базовый
риск 10 и оценку 9, а подтверждённый меткой `verified`/`trusted` — 10. Оценка
вычисляется как `10 - risk / 10` с ограничением 1..10.

## Запуск

```bash
cd flowaml
cp .env.example .env
cargo run --release
```

Переменные окружения:

- `FLOWAML_DATABASE_URL` (или `DATABASE_URL`) — строка подключения PostgreSQL;
- `FLOWAML_BIND` — адрес прослушивания, по умолчанию `127.0.0.1:8787`;
- `FLOWAML_API_KEY` (или `DATA_SECRET`) — общий ключ для `/v1/*`; передаётся в
  `x-spider-key`, `x-api-key` или `Authorization: Bearer <key>`;
- `FLOWAML_CACHE_TTL_SECS` — время кеширования результата проверки в PostgreSQL,
  по умолчанию `300` секунд.

Схема таблиц (`aml_entries`, `aml_checks`, `aml_requests`) применяется автоматически
при старте.

## API

Полная спецификация — в [`docs/API.md`](docs/API.md).

```bash
curl -H "x-spider-key: $FLOWAML_API_KEY" \
  "http://127.0.0.1:8787/v1/check?network=ethereum&address=0x1111111111111111111111111111111111111111"
```

Ответ содержит `score` (1–10), `rating` (`safe`/`mistrust`/`danger`), `risk_score`,
`findings`, `breakdown`, `checked_at`, `expires_at` и `cached`. Для совместимости также
возвращаются поля `risk` и `level` (`low`/`medium`/`high`/`critical`).

## Тесты

```bash
cargo test
```

Интеграционные проверки с PostgreSQL в репозиторий не входят; для ручной проверки
запустите сервис с доступной базой и выполните запросы из документации API.
