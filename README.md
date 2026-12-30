# Pay3Flow

Pay3Flow ищет маршруты обмена фиатных валют и криптовалют. Веб-приложение
[pay3flow-svelte-frontend](pay3flow-svelte-frontend/) обращается к единому
HTTP и WebSocket API. [Caddy](deploy/backend.Caddyfile) направляет запросы
в один из четырёх сервисов.

| Каталог | Исполняемый файл | Задачи |
| --- | --- | --- |
| [swap](swap/) | `pay3flow-swap` | Поиск и виртуализация маршрутов, провайдеры, обмены, инструкции, OpenAPI |
| [otc](otc/) | `pay3flow-otc` | OTC-объявления, заявки, расчёты, подпись переводов и фоновые задачи |
| [b2b](b2b/) | `pay3flow-b2b` | Мерчанты, платежи, счета и уведомления |
| [users](users/) | `pay3flow-users` | Профили, сессии, аватары, привязка кошельков, рефералы и Telegram |

У каждого сервиса свой пакет Cargo, процесс и образ. Все используют одну
базу PostgreSQL и общие настройки из [config.toml](config.toml).
В [core](core/) находятся две библиотеки и [миграции](core/migrations/).
При сборке Cargo подключает [runtime](core/runtime/) для доступа к БД,
HTTP и проверки сессий и [wallets](core/wallets/) для работы с кошельками.
Например, users выдаёт сессию, а OTC проверяет её тем же кодом.
У `core` нет отдельного процесса или сетевого адреса.
SWAP применяет миграции при запуске. Остальные сервисы ждут его готовности.

## Локальный запуск

Из корня репозитория выполните команды для Docker Compose v2.24 или новее.

```sh
docker compose up -d --build backend pay3flow-svelte-frontend flowaml
docker compose ps
curl -fsS http://localhost:8080/health/ready
```

Интерфейс доступен на <http://localhost:3000>, шлюз API — на
<http://localhost:8080>. Для локальной разработки используются тестовые
значения. Свои ключи задайте в `.env` по образцу [.env.example](.env.example).
При переходе со старой структуры перенесите настройки из `backend/.env`.
Команда `docker compose down` останавливает стек и сохраняет тома с данными.

## Сборка одного сервиса

Для примера соберём OTC из корня рабочего пространства. Для других
сервисов замените `otc` на `swap`, `b2b` или `users`.

```sh
cargo build --locked -p pay3flow-otc --bin pay3flow-otc
docker build -f deploy/service.Dockerfile --build-arg SERVICE=otc -t pay3flow-otc:local .
```

[Разработка и тесты](docs/development.md) · [Архитектура](docs/project-overview.md#backend-services)
· [Настройки](docs/configuration.md) · [Развёртывание в Kubernetes и откат](deploy/README.md)
