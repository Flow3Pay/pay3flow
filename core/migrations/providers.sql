-- Generated from providers/**/Providerfile. Do not edit by hand.
-- Regenerate with: cargo run --bin providerfile
-- The application embeds this migration; Providerfiles are not read at runtime.
DELETE FROM providers
WHERE source_file LIKE '%/Providerfile'
AND (slug, operation) NOT IN (('0x', 'buy'), ('0x', 'sell'), ('bestchange', 'buy'), ('bestchange', 'sell'), ('binance', 'buy'), ('binance', 'sell'), ('bitcoin-center', 'buy'), ('bitcoin-center', 'sell'), ('bitget', 'buy'), ('bitget', 'sell'), ('bncex', 'buy'), ('bncex', 'sell'), ('bybit', 'buy'), ('bybit', 'sell'), ('cifra-broker', 'buy'), ('cifra-broker', 'sell'), ('cow-swap', 'buy'), ('cow-swap', 'sell'), ('crypto-office', 'buy'), ('crypto-office', 'sell'), ('dzengi', 'buy'), ('dzengi', 'sell'), ('gate', 'buy'), ('gate', 'sell'), ('htx', 'buy'), ('htx', 'sell'), ('id-pay', 'buy'), ('id-pay', 'sell'), ('mexc', 'buy'), ('mexc', 'sell'), ('near-intents', 'buy'), ('near-intents', 'sell'), ('okx', 'buy'), ('okx', 'sell'), ('papa-change', 'buy'), ('papa-change', 'sell'), ('pay3flow-otc', 'buy'), ('pay3flow-otc', 'sell'), ('rapira', 'buy'), ('rapira', 'sell'), ('relay', 'buy'), ('relay', 'sell'), ('skylabs', 'buy'), ('skylabs', 'sell'), ('solunex', 'buy'), ('solunex', 'sell'), ('symbiosis', 'buy'), ('symbiosis', 'sell'), ('whitebird', 'buy'), ('whitebird', 'sell'));

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('0x', 'buy', 'https://matcha.xyz/', '0x Buy', ARRAY['ETH', 'USDC', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"0x Swap API v2 token quotes, enabled when the server has ZEROX_API_KEY. Token and network availability depends on the selected route.","steps":["Open Matcha and select the source and destination tokens and networks.","Review the quoted output, network fees, and slippage in Matcha.","Connect your wallet and confirm the transaction only after checking the network and token addresses."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open Matcha by 0x","url":"https://matcha.xyz/"}],"review_sources":[]}'::JSONB, '0x/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('0x', 'sell', 'https://matcha.xyz/', '0x Sell', ARRAY['ETH', 'USDC', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"0x Swap API v2 token quotes, enabled when the server has ZEROX_API_KEY. Token and network availability depends on the selected route.","steps":["Open Matcha and select the source and destination tokens and networks.","Review the quoted output, network fees, and slippage in Matcha.","Connect your wallet and confirm the transaction only after checking the network and token addresses."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open Matcha by 0x","url":"https://matcha.xyz/"}],"review_sources":[]}'::JSONB, '0x/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bestchange', 'buy', 'https://www.bestchange.com/?p=1345467', 'BestChange Buy', ARRAY['BYN', 'EUR', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":null,"futures":null,"bestchange":{"endpoint":"https://bestchange.app","api_key_env":"BESTCHANGE_API_KEY","public_endpoint":"https://www.bestchange.com","affiliate_id":"1345467","language":"ru","timeout_ms":10000,"max_results":100}}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, 'bestchange/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bestchange', 'sell', 'https://www.bestchange.com/?p=1345467', 'BestChange Sell', ARRAY['BYN', 'EUR', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":null,"futures":null,"bestchange":{"endpoint":"https://bestchange.app","api_key_env":"BESTCHANGE_API_KEY","public_endpoint":"https://www.bestchange.com","affiliate_id":"1345467","language":"ru","timeout_ms":10000,"max_results":100}}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, 'bestchange/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('binance', 'buy', 'https://www.binance.com', 'Binance Buy', ARRAY['ALL']::TEXT[], ARRAY['RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search","method":"POST","headers":{"Origin":"https://www.binance.com","Referer":"https://www.binance.com/"},"asset_codes":{},"supported_assets":["ALL"],"excluded_fiats":["RUB"],"payment_method_aliases":{"A-Bank":["A-Bank","ABank"],"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank CenterCredit":["Bank CenterCredit","BCC"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Bank Reshenie","Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Bereke Bank":["Bereke Bank"],"Credo Bank":["CREDOBANK"],"Eurasian Bank":["Eurasian Bank"],"ForteBank":["ForteBank","Forte Bank"],"Freedom Bank":["Freedom Bank","Freedom Bank Kazakhstan"],"Halyk Bank":["Halyk Bank","Halyk Bank Transfer"],"Jusan Bank":["Jusan Bank","Jusan"],"Kaspi Bank":["Kaspi.kz","Kaspi Gold","Kaspi Bank Transfer"],"Liberty Bank":["LIBERTYBANK"],"Monobank":["Monobank","Mono Bank"],"Oschadbank":["Oschadbank","Oschad Bank"],"PUMB":["PUMB","First Ukrainian International Bank"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"PrivatBank":["PrivatBank","Privat Bank"],"Raiffeisen Bank Aval":["Raiffeisen Bank","Raiffeisenbank Aval"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"Sense Bank":["Sense Bank","Alfa-Bank Ukraine"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"UkrSibbank":["UkrSibbank","UkrSib Bank"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":10000,"max_results":100,"page_size":20,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{},"request_json":"{\"fiat\":\"{{fiat}}\",\"page\":\"{{page_number}}\",\"rows\":\"{{limit_number}}\",\"tradeType\":\"BUY\",\"asset\":\"{{asset}}\",\"countries\":[],\"proMerchantAds\":false,\"shieldMerchantAds\":false,\"publisherType\":null,\"payTypes\":[],\"additionalKycVerifyFilter\":0}","amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"000000","success_missing_allowed":false,"error_pointer":"/message","offer":null},"sell":{"query":{},"request_json":"{\"fiat\":\"{{fiat}}\",\"page\":\"{{page_number}}\",\"rows\":\"{{limit_number}}\",\"tradeType\":\"SELL\",\"asset\":\"{{asset}}\",\"countries\":[],\"proMerchantAds\":false,\"shieldMerchantAds\":false,\"publisherType\":null,\"payTypes\":[],\"additionalKycVerifyFilter\":0}","amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"000000","success_missing_allowed":false,"error_pointer":"/message","offer":null},"offer":{"ad_id_pointer":"/adv/advNo","fiat_pointer":"/adv/fiatUnit","asset_pointer":"/adv/asset","price_pointer":"/adv/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/adv/tradableQuantity","min_fiat_pointer":"/adv/minSingleTransAmount","max_fiat_pointer":"/adv/maxSingleTransAmount","payment_methods_pointer":"/adv/tradeMethods","payment_method_value_pointer":"/tradeMethodName","payment_method_fallback_pointer":"/identifier","pay_time_limit_pointer":"/adv/payTimeLimit","advertiser_id_pointer":"/advertiser/userNo","advertiser_nickname_pointer":"/advertiser/nickName","advertiser_user_type_pointer":"/advertiser/userType","merchant_conditions":[{"pointer":"/advertiser/merchantGroupMember","operator":"truthy","value":null},{"pointer":"/advertiser/userType","operator":"equals_ci","value":"merchant"}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/advertiser/monthOrderCount","completion_rate_pointer":"/advertiser/monthFinishRate","positive_rate_pointer":"/advertiser/positiveRate","source_url_template":"https://c2c.binance.com/en/adv?code={{item:/adv/advNo}}","source_url_is_exact":true,"advertiser_profile_url_template":"https://c2c.binance.com/en/advertiserDetail?advertiserNo={{item:/advertiser/userNo}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.binance.com/api/v3/ticker/bookTicker","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":{"kind":"http_json","endpoint":"https://fapi.binance.com/fapi/v1/ticker/bookTicker","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Binance P2P listings can change before an order is placed. Open the listing in Binance and use the terms shown in the order.","steps":["Match the advertiser nickname and advertisement ID, then confirm the amount, price, limits, and payment method in Binance."],"buy_steps":["Create a buy order only if the listing still matches. Pay only to the recipient details shown in that order, then mark it paid in Binance after the transfer succeeds."],"sell_steps":["Create a sell order only if the listing still matches. Release crypto in Binance only after the payment is visible in your own bank or payment account."],"links":[{"label":"Binance P2P","url":"https://p2p.binance.com/"}],"review_sources":[]}'::JSONB, 'binance/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('binance', 'sell', 'https://www.binance.com', 'Binance Sell', ARRAY['ALL']::TEXT[], ARRAY['RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search","method":"POST","headers":{"Origin":"https://www.binance.com","Referer":"https://www.binance.com/"},"asset_codes":{},"supported_assets":["ALL"],"excluded_fiats":["RUB"],"payment_method_aliases":{"A-Bank":["A-Bank","ABank"],"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank CenterCredit":["Bank CenterCredit","BCC"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Bank Reshenie","Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Bereke Bank":["Bereke Bank"],"Credo Bank":["CREDOBANK"],"Eurasian Bank":["Eurasian Bank"],"ForteBank":["ForteBank","Forte Bank"],"Freedom Bank":["Freedom Bank","Freedom Bank Kazakhstan"],"Halyk Bank":["Halyk Bank","Halyk Bank Transfer"],"Jusan Bank":["Jusan Bank","Jusan"],"Kaspi Bank":["Kaspi.kz","Kaspi Gold","Kaspi Bank Transfer"],"Liberty Bank":["LIBERTYBANK"],"Monobank":["Monobank","Mono Bank"],"Oschadbank":["Oschadbank","Oschad Bank"],"PUMB":["PUMB","First Ukrainian International Bank"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"PrivatBank":["PrivatBank","Privat Bank"],"Raiffeisen Bank Aval":["Raiffeisen Bank","Raiffeisenbank Aval"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"Sense Bank":["Sense Bank","Alfa-Bank Ukraine"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"UkrSibbank":["UkrSibbank","UkrSib Bank"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":10000,"max_results":100,"page_size":20,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{},"request_json":"{\"fiat\":\"{{fiat}}\",\"page\":\"{{page_number}}\",\"rows\":\"{{limit_number}}\",\"tradeType\":\"BUY\",\"asset\":\"{{asset}}\",\"countries\":[],\"proMerchantAds\":false,\"shieldMerchantAds\":false,\"publisherType\":null,\"payTypes\":[],\"additionalKycVerifyFilter\":0}","amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"000000","success_missing_allowed":false,"error_pointer":"/message","offer":null},"sell":{"query":{},"request_json":"{\"fiat\":\"{{fiat}}\",\"page\":\"{{page_number}}\",\"rows\":\"{{limit_number}}\",\"tradeType\":\"SELL\",\"asset\":\"{{asset}}\",\"countries\":[],\"proMerchantAds\":false,\"shieldMerchantAds\":false,\"publisherType\":null,\"payTypes\":[],\"additionalKycVerifyFilter\":0}","amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"000000","success_missing_allowed":false,"error_pointer":"/message","offer":null},"offer":{"ad_id_pointer":"/adv/advNo","fiat_pointer":"/adv/fiatUnit","asset_pointer":"/adv/asset","price_pointer":"/adv/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/adv/tradableQuantity","min_fiat_pointer":"/adv/minSingleTransAmount","max_fiat_pointer":"/adv/maxSingleTransAmount","payment_methods_pointer":"/adv/tradeMethods","payment_method_value_pointer":"/tradeMethodName","payment_method_fallback_pointer":"/identifier","pay_time_limit_pointer":"/adv/payTimeLimit","advertiser_id_pointer":"/advertiser/userNo","advertiser_nickname_pointer":"/advertiser/nickName","advertiser_user_type_pointer":"/advertiser/userType","merchant_conditions":[{"pointer":"/advertiser/merchantGroupMember","operator":"truthy","value":null},{"pointer":"/advertiser/userType","operator":"equals_ci","value":"merchant"}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/advertiser/monthOrderCount","completion_rate_pointer":"/advertiser/monthFinishRate","positive_rate_pointer":"/advertiser/positiveRate","source_url_template":"https://c2c.binance.com/en/adv?code={{item:/adv/advNo}}","source_url_is_exact":true,"advertiser_profile_url_template":"https://c2c.binance.com/en/advertiserDetail?advertiserNo={{item:/advertiser/userNo}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.binance.com/api/v3/ticker/bookTicker","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":{"kind":"http_json","endpoint":"https://fapi.binance.com/fapi/v1/ticker/bookTicker","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Binance P2P listings can change before an order is placed. Open the listing in Binance and use the terms shown in the order.","steps":["Match the advertiser nickname and advertisement ID, then confirm the amount, price, limits, and payment method in Binance."],"buy_steps":["Create a buy order only if the listing still matches. Pay only to the recipient details shown in that order, then mark it paid in Binance after the transfer succeeds."],"sell_steps":["Create a sell order only if the listing still matches. Release crypto in Binance only after the payment is visible in your own bank or payment account."],"links":[{"label":"Binance P2P","url":"https://p2p.binance.com/"}],"review_sources":[]}'::JSONB, 'binance/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bitcoin-center', 'buy', 'https://www.bitcoincenter.am/en/?from=WIREAMD&to=USDTSOL', 'Bitcoin Center Buy', ARRAY['AMD']::TEXT[], ARRAY[]::TEXT[], ARRAY['Bank Transfer']::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://www.bitcoincenter.am/service/api/v1/public/exchanger/route/get/one/","method":"GET","headers":{"Accept":"application/json","Lang":"en","Origin":"https://www.bitcoincenter.am","Referer":"https://www.bitcoincenter.am/en/"},"asset_codes":{"USDT":"USDTSOL"},"supported_assets":["USDT"],"supported_fiats":["AMD"],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":100000.0,"asset_probe_amount":100.0,"default_min_fiat":50000.0,"default_max_fiat":10000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{"id":"6a75d602f50f4685ab92bfd0","lang":"en"},"request_json":null,"amount_mode":"fiat_probe","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/error/message","offer":{"ad_id_pointer":"/data/route/routeId","fiat_pointer":"/data/route/from/symbol","asset_pointer":"/data/route/to/xml","network":"solana","price_pointer":"/data/route/rate/in","fiat_amount_pointer":null,"asset_amount_pointer":null,"output_fee_pointer":"/data/route/rate/outFeeAmount","price_inverted":false,"available_asset_pointer":"/data/route/rate/amount","min_fiat_pointer":"/data/route/from/min","max_fiat_pointer":"/data/route/from/max","payment_methods_pointer":"/data/route/from/name","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/data/route/orderTTL","advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bitcoincenter.am/en/?from=WIREAMD&to=USDTSOL","source_url_is_exact":true,"advertiser_profile_url_template":null}},"sell":{"query":{"id":"6a75d54ef50f4685ab92bdd3","lang":"en"},"request_json":null,"amount_mode":"asset_probe","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/error/message","offer":{"ad_id_pointer":"/data/route/routeId","fiat_pointer":"/data/route/to/symbol","asset_pointer":"/data/route/from/xml","network":"solana","price_pointer":"/data/route/rate/out","fiat_amount_pointer":null,"asset_amount_pointer":null,"output_fee_pointer":"/data/route/rate/outFeeAmount","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":"/data/route/to/name","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/data/route/orderTTL","advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bitcoincenter.am/en/?from=USDTSOL&to=WIREAMD","source_url_is_exact":true,"advertiser_profile_url_template":null}},"offer":null,"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The effective Pay3Flow rate includes Bitcoin Center''s fixed output fee reported by the live route API; bank and blockchain charges may still apply.","docs_url":"https://www.bitcoincenter.am/en/?from=WIREAMD&to=USDTSOL"}'::JSONB, '{"description":"Check the current exchange terms in Bitcoin Center before paying.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"trustpilot","url":"https://www.trustpilot.com/review/bitcoincenter.am"}]}'::JSONB, 'bitcoin-center/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bitcoin-center', 'sell', 'https://www.bitcoincenter.am/en/?from=USDTSOL&to=WIREAMD', 'Bitcoin Center Sell', ARRAY['AMD']::TEXT[], ARRAY[]::TEXT[], ARRAY['Bank Transfer']::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://www.bitcoincenter.am/service/api/v1/public/exchanger/route/get/one/","method":"GET","headers":{"Accept":"application/json","Lang":"en","Origin":"https://www.bitcoincenter.am","Referer":"https://www.bitcoincenter.am/en/"},"asset_codes":{"USDT":"USDTSOL"},"supported_assets":["USDT"],"supported_fiats":["AMD"],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":100000.0,"asset_probe_amount":100.0,"default_min_fiat":50000.0,"default_max_fiat":10000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{"id":"6a75d602f50f4685ab92bfd0","lang":"en"},"request_json":null,"amount_mode":"fiat_probe","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/error/message","offer":{"ad_id_pointer":"/data/route/routeId","fiat_pointer":"/data/route/from/symbol","asset_pointer":"/data/route/to/xml","network":"solana","price_pointer":"/data/route/rate/in","fiat_amount_pointer":null,"asset_amount_pointer":null,"output_fee_pointer":"/data/route/rate/outFeeAmount","price_inverted":false,"available_asset_pointer":"/data/route/rate/amount","min_fiat_pointer":"/data/route/from/min","max_fiat_pointer":"/data/route/from/max","payment_methods_pointer":"/data/route/from/name","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/data/route/orderTTL","advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bitcoincenter.am/en/?from=WIREAMD&to=USDTSOL","source_url_is_exact":true,"advertiser_profile_url_template":null}},"sell":{"query":{"id":"6a75d54ef50f4685ab92bdd3","lang":"en"},"request_json":null,"amount_mode":"asset_probe","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/error/message","offer":{"ad_id_pointer":"/data/route/routeId","fiat_pointer":"/data/route/to/symbol","asset_pointer":"/data/route/from/xml","network":"solana","price_pointer":"/data/route/rate/out","fiat_amount_pointer":null,"asset_amount_pointer":null,"output_fee_pointer":"/data/route/rate/outFeeAmount","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":"/data/route/to/name","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/data/route/orderTTL","advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bitcoincenter.am/en/?from=USDTSOL&to=WIREAMD","source_url_is_exact":true,"advertiser_profile_url_template":null}},"offer":null,"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The effective Pay3Flow rate includes Bitcoin Center''s fixed output fee reported by the live route API; bank and blockchain charges may still apply.","docs_url":"https://www.bitcoincenter.am/en/?from=WIREAMD&to=USDTSOL"}'::JSONB, '{"description":"Check the current exchange terms in Bitcoin Center before paying.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"trustpilot","url":"https://www.trustpilot.com/review/bitcoincenter.am"}]}'::JSONB, 'bitcoin-center/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bitget', 'buy', 'https://www.bitget.com', 'Bitget Buy', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.bitget.com/v1/p2p/pub/adv/queryAdvList","method":"POST","headers":{"Origin":"https://www.bitget.com","Referer":"https://www.bitget.com/p2p-trade"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Credo Bank":["CREDOBANK"],"Liberty Bank":["LIBERTYBANK"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"]},"timeout_ms":4000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{},"request_json":"{\"side\":1,\"pageNo\":1,\"pageSize\":\"{{limit_number}}\",\"coinCode\":\"{{asset}}\",\"fiatCode\":\"{{fiat}}\"}","amount_mode":"query_or_empty","items_pointer":"/data/dataList","success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"sell":{"query":{},"request_json":"{\"side\":2,\"pageNo\":1,\"pageSize\":\"{{limit_number}}\",\"coinCode\":\"{{asset}}\",\"fiatCode\":\"{{fiat}}\"}","amount_mode":"query_or_empty","items_pointer":"/data/dataList","success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"offer":{"ad_id_pointer":"/adNo","fiat_pointer":"/fiatCode","asset_pointer":"/coinCode","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/editAmount","min_fiat_pointer":"/minAmount","max_fiat_pointer":"/maxAmount","payment_methods_pointer":"/paymethodInfo","payment_method_value_pointer":"/paymethodName","payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/payDuration","advertiser_id_pointer":"/encryptUserId","advertiser_nickname_pointer":"/nickName","advertiser_user_type_pointer":"/certifiedMerchant","merchant_conditions":[{"pointer":"/certifiedMerchant","operator":"truthy","value":null}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/thirtyTunoverNum","completion_rate_pointer":"/thirtyCompletionRate","positive_rate_pointer":"/goodEvaluationRate","source_url_template":"https://www.bitget.com/p2p-trade/{{side}}?fiatName={{fiat}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.bitget.com/p2p-trade/user/{{item:/encryptUserId}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.bitget.com/api/v2/spot/market/tickers","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/symbol","bid_pointer":"/bidPr","ask_pointer":"/askPr","symbol_remove":null,"success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg"},"futures":{"kind":"http_json","endpoint":"https://api.bitget.com/api/v2/mix/market/tickers","method":"GET","headers":{},"query":{"productType":"USDT-FUTURES"},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/symbol","bid_pointer":"/bidPr","ask_pointer":"/askPr","symbol_remove":null,"success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg"},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Bitget P2P offers may change. Check the live advertisement and order details in Bitget.","steps":["Match the advertiser and advertisement ID, then verify the amount, rate, limits, and payment method in Bitget."],"buy_steps":["Pay only to the details shown in the active Bitget order. Confirm payment in Bitget after the transfer succeeds."],"sell_steps":["Release crypto in Bitget only after the payment is visible in your own bank or payment account."],"links":[{"label":"Bitget P2P","url":"https://www.bitget.com/p2p-trade"}],"review_sources":[]}'::JSONB, 'bitget/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bitget', 'sell', 'https://www.bitget.com', 'Bitget Sell', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.bitget.com/v1/p2p/pub/adv/queryAdvList","method":"POST","headers":{"Origin":"https://www.bitget.com","Referer":"https://www.bitget.com/p2p-trade"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Credo Bank":["CREDOBANK"],"Liberty Bank":["LIBERTYBANK"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"]},"timeout_ms":4000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{},"request_json":"{\"side\":1,\"pageNo\":1,\"pageSize\":\"{{limit_number}}\",\"coinCode\":\"{{asset}}\",\"fiatCode\":\"{{fiat}}\"}","amount_mode":"query_or_empty","items_pointer":"/data/dataList","success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"sell":{"query":{},"request_json":"{\"side\":2,\"pageNo\":1,\"pageSize\":\"{{limit_number}}\",\"coinCode\":\"{{asset}}\",\"fiatCode\":\"{{fiat}}\"}","amount_mode":"query_or_empty","items_pointer":"/data/dataList","success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"offer":{"ad_id_pointer":"/adNo","fiat_pointer":"/fiatCode","asset_pointer":"/coinCode","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/editAmount","min_fiat_pointer":"/minAmount","max_fiat_pointer":"/maxAmount","payment_methods_pointer":"/paymethodInfo","payment_method_value_pointer":"/paymethodName","payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/payDuration","advertiser_id_pointer":"/encryptUserId","advertiser_nickname_pointer":"/nickName","advertiser_user_type_pointer":"/certifiedMerchant","merchant_conditions":[{"pointer":"/certifiedMerchant","operator":"truthy","value":null}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/thirtyTunoverNum","completion_rate_pointer":"/thirtyCompletionRate","positive_rate_pointer":"/goodEvaluationRate","source_url_template":"https://www.bitget.com/p2p-trade/{{side}}?fiatName={{fiat}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.bitget.com/p2p-trade/user/{{item:/encryptUserId}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.bitget.com/api/v2/spot/market/tickers","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/symbol","bid_pointer":"/bidPr","ask_pointer":"/askPr","symbol_remove":null,"success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg"},"futures":{"kind":"http_json","endpoint":"https://api.bitget.com/api/v2/mix/market/tickers","method":"GET","headers":{},"query":{"productType":"USDT-FUTURES"},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/symbol","bid_pointer":"/bidPr","ask_pointer":"/askPr","symbol_remove":null,"success_pointer":"/code","success_value":"00000","success_missing_allowed":false,"error_pointer":"/msg"},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Bitget P2P offers may change. Check the live advertisement and order details in Bitget.","steps":["Match the advertiser and advertisement ID, then verify the amount, rate, limits, and payment method in Bitget."],"buy_steps":["Pay only to the details shown in the active Bitget order. Confirm payment in Bitget after the transfer succeeds."],"sell_steps":["Release crypto in Bitget only after the payment is visible in your own bank or payment account."],"links":[{"label":"Bitget P2P","url":"https://www.bitget.com/p2p-trade"}],"review_sources":[]}'::JSONB, 'bitget/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bncex', 'buy', 'https://www.bncex.com/en', 'bncex Buy', ARRAY['AMD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://www.bncex.com/api/exchange/quote","method":"POST","headers":{"Accept":"application/json","Origin":"https://www.bncex.com","Referer":"https://www.bncex.com/en"},"asset_codes":{},"supported_assets":["USDT","USDC"],"supported_fiats":["AMD"],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":100000.0,"asset_probe_amount":100.0,"default_min_fiat":10000.0,"default_max_fiat":50000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{},"request_json":"{\"type\":\"BUY_{{asset}}\",\"network\":\"TRC20\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","request_json_variants":["{\"type\":\"BUY_{{asset}}\",\"network\":\"ETH\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"BSC\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"POLYGON\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"ARBITRUM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"OPTIMISM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"BASE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"AVALANCHE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"SOLANA\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}"],"amount_mode":"fiat_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":null,"asset_pointer":"/token","network_pointer":"/network","price_pointer":null,"fiat_amount_pointer":"/amountAmd","asset_amount_pointer":"/amountUsdt","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bncex.com/en","source_url_is_exact":false,"advertiser_profile_url_template":null}},"sell":{"query":{},"request_json":"{\"type\":\"SELL_{{asset}}\",\"network\":\"TRC20\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","request_json_variants":["{\"type\":\"SELL_{{asset}}\",\"network\":\"ETH\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"BSC\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"POLYGON\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"ARBITRUM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"OPTIMISM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"BASE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"AVALANCHE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"SOLANA\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}"],"amount_mode":"asset_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":null,"asset_pointer":"/token","network_pointer":"/network","price_pointer":null,"fiat_amount_pointer":"/amountAmd","asset_amount_pointer":"/amountUsdt","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bncex.com/en","source_url_is_exact":false,"advertiser_profile_url_template":null}},"offer":null,"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The live calculator quote includes bncex''s amount-tiered exchange percentage and selected network fee. Bank or card charges may be separate.","docs_url":"https://www.bncex.com/en"}'::JSONB, '{"description":"Check the current bncex rate, network, and payout amount before exchanging.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"yandex-maps","url":"https://yandex.com/maps/org/bncex/149025252431/reviews/"}]}'::JSONB, 'bncex/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bncex', 'sell', 'https://www.bncex.com/en', 'bncex Sell', ARRAY['AMD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://www.bncex.com/api/exchange/quote","method":"POST","headers":{"Accept":"application/json","Origin":"https://www.bncex.com","Referer":"https://www.bncex.com/en"},"asset_codes":{},"supported_assets":["USDT","USDC"],"supported_fiats":["AMD"],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":100000.0,"asset_probe_amount":100.0,"default_min_fiat":10000.0,"default_max_fiat":50000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{},"request_json":"{\"type\":\"BUY_{{asset}}\",\"network\":\"TRC20\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","request_json_variants":["{\"type\":\"BUY_{{asset}}\",\"network\":\"ETH\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"BSC\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"POLYGON\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"ARBITRUM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"OPTIMISM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"BASE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"AVALANCHE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}","{\"type\":\"BUY_{{asset}}\",\"network\":\"SOLANA\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountAmd\":\"{{amount_number}}\"}"],"amount_mode":"fiat_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":null,"asset_pointer":"/token","network_pointer":"/network","price_pointer":null,"fiat_amount_pointer":"/amountAmd","asset_amount_pointer":"/amountUsdt","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bncex.com/en","source_url_is_exact":false,"advertiser_profile_url_template":null}},"sell":{"query":{},"request_json":"{\"type\":\"SELL_{{asset}}\",\"network\":\"TRC20\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","request_json_variants":["{\"type\":\"SELL_{{asset}}\",\"network\":\"ETH\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"BSC\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"POLYGON\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"ARBITRUM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"OPTIMISM\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"BASE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"AVALANCHE\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}","{\"type\":\"SELL_{{asset}}\",\"network\":\"SOLANA\",\"paymentMethod\":\"NON_CASH\",\"fiatDestination\":\"ACCOUNT\",\"token\":\"{{asset}}\",\"amountUsdt\":\"{{amount_number}}\"}"],"amount_mode":"asset_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":null,"asset_pointer":"/token","network_pointer":"/network","price_pointer":null,"fiat_amount_pointer":"/amountAmd","asset_amount_pointer":"/amountUsdt","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://www.bncex.com/en","source_url_is_exact":false,"advertiser_profile_url_template":null}},"offer":null,"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The live calculator quote includes bncex''s amount-tiered exchange percentage and selected network fee. Bank or card charges may be separate.","docs_url":"https://www.bncex.com/en"}'::JSONB, '{"description":"Check the current bncex rate, network, and payout amount before exchanging.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"yandex-maps","url":"https://yandex.com/maps/org/bncex/149025252431/reviews/"}]}'::JSONB, 'bncex/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bybit', 'buy', 'https://www.bybit.com', 'Bybit Buy', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://api2.bybit.com/fiat/otc/item/online","method":"POST","headers":{"Origin":"https://www.bybit.com","Referer":"https://www.bybit.com/"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"A-Bank":["A-Bank","ABank"],"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank CenterCredit":["Bank CenterCredit","BCC"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Bereke Bank":["Bereke Bank"],"Credo Bank":["CREDOBANK"],"Eurasian Bank":["Eurasian Bank"],"ForteBank":["ForteBank","Forte Bank"],"Freedom Bank":["Freedom Bank","Freedom Bank Kazakhstan"],"Halyk Bank":["Halyk Bank","Halyk Bank Transfer"],"Jusan Bank":["Jusan Bank","Jusan"],"Kaspi Bank":["Kaspi.kz","Kaspi Gold","Kaspi Bank Transfer"],"Liberty Bank":["LIBERTYBANK"],"Monobank":["Monobank","Mono Bank"],"Oschadbank":["Oschadbank","Oschad Bank"],"PUMB":["PUMB","First Ukrainian International Bank"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"PrivatBank":["PrivatBank","Privat Bank"],"Raiffeisen Bank Aval":["Raiffeisen Bank","Raiffeisenbank Aval"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"Sense Bank":["Sense Bank","Alfa-Bank Ukraine"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"UkrSibbank":["UkrSibbank","UkrSib Bank"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":4000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{},"request_json":"{\"userId\":\"\",\"tokenId\":\"{{asset}}\",\"currencyId\":\"{{fiat}}\",\"payment\":[],\"side\":\"1\",\"size\":\"{{limit}}\",\"page\":\"1\",\"amount\":\"{{amount}}\",\"authMaker\":false,\"canTrade\":false}","amount_mode":"query_or_empty","items_pointer":"/result/items","success_pointer":"/ret_code","success_value":"0","success_missing_allowed":false,"error_pointer":"/ret_msg","offer":null},"sell":{"query":{},"request_json":"{\"userId\":\"\",\"tokenId\":\"{{asset}}\",\"currencyId\":\"{{fiat}}\",\"payment\":[],\"side\":\"0\",\"size\":\"{{limit}}\",\"page\":\"1\",\"amount\":\"{{amount}}\",\"authMaker\":false,\"canTrade\":false}","amount_mode":"query_or_empty","items_pointer":"/result/items","success_pointer":"/ret_code","success_value":"0","success_missing_allowed":false,"error_pointer":"/ret_msg","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":"/currencyId","asset_pointer":"/tokenId","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/quantity","min_fiat_pointer":"/minAmount","max_fiat_pointer":"/maxAmount","payment_methods_pointer":"/payments","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/paymentPeriod","advertiser_id_pointer":"/userMaskId","advertiser_nickname_pointer":"/nickName","advertiser_user_type_pointer":"/userType","merchant_conditions":[{"pointer":"/authTag","operator":"non_empty","value":null},{"pointer":"/userType","operator":"not_equals_ci","value":"personal"}],"verified_conditions":[{"pointer":"/authStatus","operator":"equals","value":"1"}],"merchant_default":false,"verified_default":false,"verified_from_merchant":false,"completed_orders_pointer":"/recentOrderNum","completion_rate_pointer":"/recentExecuteRate","positive_rate_pointer":null,"source_url_template":"https://www.bybit.com/fiat/trade/otc/?token={{asset}}&fiat={{fiat}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.bybit.com/en/p2p/profile/{{item:/userMaskId}}/{{asset}}/{{fiat}}/item"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.bybit.com/v5/market/tickers","method":"GET","headers":{},"query":{"category":"spot"},"request_json":null,"timeout_ms":10000,"items_pointer":"/result/list","symbol_pointer":"/symbol","bid_pointer":"/bid1Price","ask_pointer":"/ask1Price","symbol_remove":null,"success_pointer":"/retCode","success_value":"0","success_missing_allowed":false,"error_pointer":"/retMsg"},"futures":{"kind":"http_json","endpoint":"https://api.bybit.com/v5/market/tickers","method":"GET","headers":{},"query":{"category":"linear"},"request_json":null,"timeout_ms":10000,"items_pointer":"/result/list","symbol_pointer":"/symbol","bid_pointer":"/bid1Price","ask_pointer":"/ask1Price","symbol_remove":null,"success_pointer":"/retCode","success_value":"0","success_missing_allowed":false,"error_pointer":"/retMsg"},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Bybit P2P results are public advertisements. Confirm that the same offer is still available in Bybit before ordering.","steps":["Match the advertiser and advertisement ID, then verify the amount, price, limits, and payment method in Bybit."],"buy_steps":["Follow the payment details in the active Bybit order and mark it paid only after sending the transfer."],"sell_steps":["Check the payment in your own account before releasing crypto in Bybit."],"links":[{"label":"Bybit P2P","url":"https://www.bybit.com/fiat/trade/otc/"}],"review_sources":[],"profile_reviews_available":false}'::JSONB, 'bybit/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('bybit', 'sell', 'https://www.bybit.com', 'Bybit Sell', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://api2.bybit.com/fiat/otc/item/online","method":"POST","headers":{"Origin":"https://www.bybit.com","Referer":"https://www.bybit.com/"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"A-Bank":["A-Bank","ABank"],"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank CenterCredit":["Bank CenterCredit","BCC"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Bereke Bank":["Bereke Bank"],"Credo Bank":["CREDOBANK"],"Eurasian Bank":["Eurasian Bank"],"ForteBank":["ForteBank","Forte Bank"],"Freedom Bank":["Freedom Bank","Freedom Bank Kazakhstan"],"Halyk Bank":["Halyk Bank","Halyk Bank Transfer"],"Jusan Bank":["Jusan Bank","Jusan"],"Kaspi Bank":["Kaspi.kz","Kaspi Gold","Kaspi Bank Transfer"],"Liberty Bank":["LIBERTYBANK"],"Monobank":["Monobank","Mono Bank"],"Oschadbank":["Oschadbank","Oschad Bank"],"PUMB":["PUMB","First Ukrainian International Bank"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"PrivatBank":["PrivatBank","Privat Bank"],"Raiffeisen Bank Aval":["Raiffeisen Bank","Raiffeisenbank Aval"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"Sense Bank":["Sense Bank","Alfa-Bank Ukraine"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"UkrSibbank":["UkrSibbank","UkrSib Bank"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":4000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{},"request_json":"{\"userId\":\"\",\"tokenId\":\"{{asset}}\",\"currencyId\":\"{{fiat}}\",\"payment\":[],\"side\":\"1\",\"size\":\"{{limit}}\",\"page\":\"1\",\"amount\":\"{{amount}}\",\"authMaker\":false,\"canTrade\":false}","amount_mode":"query_or_empty","items_pointer":"/result/items","success_pointer":"/ret_code","success_value":"0","success_missing_allowed":false,"error_pointer":"/ret_msg","offer":null},"sell":{"query":{},"request_json":"{\"userId\":\"\",\"tokenId\":\"{{asset}}\",\"currencyId\":\"{{fiat}}\",\"payment\":[],\"side\":\"0\",\"size\":\"{{limit}}\",\"page\":\"1\",\"amount\":\"{{amount}}\",\"authMaker\":false,\"canTrade\":false}","amount_mode":"query_or_empty","items_pointer":"/result/items","success_pointer":"/ret_code","success_value":"0","success_missing_allowed":false,"error_pointer":"/ret_msg","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":"/currencyId","asset_pointer":"/tokenId","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/quantity","min_fiat_pointer":"/minAmount","max_fiat_pointer":"/maxAmount","payment_methods_pointer":"/payments","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/paymentPeriod","advertiser_id_pointer":"/userMaskId","advertiser_nickname_pointer":"/nickName","advertiser_user_type_pointer":"/userType","merchant_conditions":[{"pointer":"/authTag","operator":"non_empty","value":null},{"pointer":"/userType","operator":"not_equals_ci","value":"personal"}],"verified_conditions":[{"pointer":"/authStatus","operator":"equals","value":"1"}],"merchant_default":false,"verified_default":false,"verified_from_merchant":false,"completed_orders_pointer":"/recentOrderNum","completion_rate_pointer":"/recentExecuteRate","positive_rate_pointer":null,"source_url_template":"https://www.bybit.com/fiat/trade/otc/?token={{asset}}&fiat={{fiat}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.bybit.com/en/p2p/profile/{{item:/userMaskId}}/{{asset}}/{{fiat}}/item"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.bybit.com/v5/market/tickers","method":"GET","headers":{},"query":{"category":"spot"},"request_json":null,"timeout_ms":10000,"items_pointer":"/result/list","symbol_pointer":"/symbol","bid_pointer":"/bid1Price","ask_pointer":"/ask1Price","symbol_remove":null,"success_pointer":"/retCode","success_value":"0","success_missing_allowed":false,"error_pointer":"/retMsg"},"futures":{"kind":"http_json","endpoint":"https://api.bybit.com/v5/market/tickers","method":"GET","headers":{},"query":{"category":"linear"},"request_json":null,"timeout_ms":10000,"items_pointer":"/result/list","symbol_pointer":"/symbol","bid_pointer":"/bid1Price","ask_pointer":"/ask1Price","symbol_remove":null,"success_pointer":"/retCode","success_value":"0","success_missing_allowed":false,"error_pointer":"/retMsg"},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Bybit P2P results are public advertisements. Confirm that the same offer is still available in Bybit before ordering.","steps":["Match the advertiser and advertisement ID, then verify the amount, price, limits, and payment method in Bybit."],"buy_steps":["Follow the payment details in the active Bybit order and mark it paid only after sending the transfer."],"sell_steps":["Check the payment in your own account before releasing crypto in Bybit."],"links":[{"label":"Bybit P2P","url":"https://www.bybit.com/fiat/trade/otc/"}],"review_sources":[],"profile_reviews_available":false}'::JSONB, 'bybit/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('cifra-broker', 'buy', 'https://cifra.by/', 'Cifra Markets Buy', ARRAY['BYN', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://api.cifra-broker.by/api/site/ticker-calculator","method":"GET","headers":{"Accept-Language":"ru-RU,ru;q=0.9","Origin":"https://cifra.by","Referer":"https://cifra.by/","User-Agent":"Mozilla/5.0 (compatible; Pay3Flow/0.1)"},"asset_codes":{},"supported_assets":["ALL"],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":1.0,"default_max_fiat":1000000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{"key":"pay3flow"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/message","offer":null},"sell":{"query":{"key":"pay3flow"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/message","offer":null},"offer":null,"rate_table":{"fiat_items_pointer":"/data/currenciesReal","fiat_code_pointer":"/code","fiat_rate_pointer":"/rate/value","asset_items_pointer":"/data/currenciesNotReal","asset_code_pointer":"/code","asset_rates_pointer":"/data/currenciesNotRealRate","fiat_codes":{"RUB":"RUR"},"source_url":"https://tradernet.by/authentication/signup"}},"market":{"kind":"http_json","endpoint":"https://api.cifra-broker.by/api/site/ticker","method":"POST","headers":{"Accept-Language":"ru-RU,ru;q=0.9","Origin":"https://cifra.by","Referer":"https://cifra.by/catalog","User-Agent":"Mozilla/5.0 (compatible; Pay3Flow/0.1)"},"query":{},"request_json":"{\"limit\":1000,\"tags\":[]}","timeout_ms":5000,"items_pointer":"/data/ticker","symbol_pointer":"/name","bid_pointer":"/ltp","ask_pointer":"/ltp","symbol_remove":"-","success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/message"},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"indicative_rate","description":"Cifra''s public calculator exposes an indicative conversion rate but no transaction, deposit, or withdrawal fee fields; confirm all execution costs before trading.","docs_url":"https://cifra.by/"}'::JSONB, '{"description":"Check the current Cifra Markets quote and account requirements before trading.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"rustore","url":"https://www.rustore.ru/catalog/app/by.ciframarkets.app/reviews"}]}'::JSONB, 'cifra-broker/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('cifra-broker', 'sell', 'https://cifra.by/', 'Cifra Markets Sell', ARRAY['BYN', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://api.cifra-broker.by/api/site/ticker-calculator","method":"GET","headers":{"Accept-Language":"ru-RU,ru;q=0.9","Origin":"https://cifra.by","Referer":"https://cifra.by/","User-Agent":"Mozilla/5.0 (compatible; Pay3Flow/0.1)"},"asset_codes":{},"supported_assets":["ALL"],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":1.0,"default_max_fiat":1000000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{"key":"pay3flow"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/message","offer":null},"sell":{"query":{"key":"pay3flow"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/message","offer":null},"offer":null,"rate_table":{"fiat_items_pointer":"/data/currenciesReal","fiat_code_pointer":"/code","fiat_rate_pointer":"/rate/value","asset_items_pointer":"/data/currenciesNotReal","asset_code_pointer":"/code","asset_rates_pointer":"/data/currenciesNotRealRate","fiat_codes":{"RUB":"RUR"},"source_url":"https://tradernet.by/authentication/signup"}},"market":{"kind":"http_json","endpoint":"https://api.cifra-broker.by/api/site/ticker","method":"POST","headers":{"Accept-Language":"ru-RU,ru;q=0.9","Origin":"https://cifra.by","Referer":"https://cifra.by/catalog","User-Agent":"Mozilla/5.0 (compatible; Pay3Flow/0.1)"},"query":{},"request_json":"{\"limit\":1000,\"tags\":[]}","timeout_ms":5000,"items_pointer":"/data/ticker","symbol_pointer":"/name","bid_pointer":"/ltp","ask_pointer":"/ltp","symbol_remove":"-","success_pointer":"/success","success_value":"true","success_missing_allowed":false,"error_pointer":"/message"},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"indicative_rate","description":"Cifra''s public calculator exposes an indicative conversion rate but no transaction, deposit, or withdrawal fee fields; confirm all execution costs before trading.","docs_url":"https://cifra.by/"}'::JSONB, '{"description":"Check the current Cifra Markets quote and account requirements before trading.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"rustore","url":"https://www.rustore.ru/catalog/app/by.ciframarkets.app/reviews"}]}'::JSONB, 'cifra-broker/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('cow-swap', 'buy', 'https://swap.cow.fi', 'CoW Swap Buy', ARRAY['COW', 'DAI', 'ETH', 'USDC', 'USDT', 'WETH']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"No universal fixed protocol percentage: market-order costs are included in the live quote; liquidity, gas, and optional partner fees can affect execution.","docs_url":"https://docs.cow.fi/cow-protocol"}'::JSONB, '{"description":"Eligible same-chain ERC20 swaps can be signed in Pay3Flow with your Ethereum wallet. Check the fresh quote and approval details in your wallet; other routes open in CoW Swap.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"trustscores","url":"https://trustscores.org/companies/defi/swap.cow.fi"}]}'::JSONB, 'cow-swap/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('cow-swap', 'sell', 'https://swap.cow.fi', 'CoW Swap Sell', ARRAY['COW', 'DAI', 'ETH', 'USDC', 'USDT', 'WETH']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"No universal fixed protocol percentage: market-order costs are included in the live quote; liquidity, gas, and optional partner fees can affect execution.","docs_url":"https://docs.cow.fi/cow-protocol"}'::JSONB, '{"description":"Eligible same-chain ERC20 swaps can be signed in Pay3Flow with your Ethereum wallet. Check the fresh quote and approval details in your wallet; other routes open in CoW Swap.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"trustscores","url":"https://trustscores.org/companies/defi/swap.cow.fi"}]}'::JSONB, 'cow-swap/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('crypto-office', 'buy', 'https://crypto-office.com/ru/exchange', 'Crypto Office Buy', ARRAY['BNB', 'BTC', 'ETH', 'SOL', 'TRX', 'USDC', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"Indicative payout is result_amount minus network_fee from the amount-specific swap quote. Recipient-dependent fees and wallet funding costs must be confirmed before execution.","docs_url":"https://developers.crypto-office.com/ru/rest-api/operations/get-swap-get-rate-info"}'::JSONB, '{"description":"Crypto Office crypto swaps. Live quotes require a server API token; supported directions come from its authenticated pair catalog.","steps":["Open Crypto Office and choose the same currencies and networks as the route.","Check the final payout, fees, recipient address and account funding requirements.","Confirm the swap in Crypto Office after reviewing its current quote."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Crypto Office API documentation","url":"https://developers.crypto-office.com/ru/rest-api/operations/get-swap-list-available-pairs"}],"review_sources":[]}'::JSONB, 'crypto-office/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('crypto-office', 'sell', 'https://crypto-office.com/ru/exchange', 'Crypto Office Sell', ARRAY['BNB', 'BTC', 'ETH', 'SOL', 'TRX', 'USDC', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"Indicative payout is result_amount minus network_fee from the amount-specific swap quote. Recipient-dependent fees and wallet funding costs must be confirmed before execution.","docs_url":"https://developers.crypto-office.com/ru/rest-api/operations/get-swap-get-rate-info"}'::JSONB, '{"description":"Crypto Office crypto swaps. Live quotes require a server API token; supported directions come from its authenticated pair catalog.","steps":["Open Crypto Office and choose the same currencies and networks as the route.","Check the final payout, fees, recipient address and account funding requirements.","Confirm the swap in Crypto Office after reviewing its current quote."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Crypto Office API documentation","url":"https://developers.crypto-office.com/ru/rest-api/operations/get-swap-list-available-pairs"}],"review_sources":[]}'::JSONB, 'crypto-office/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('dzengi', 'buy', 'https://dzengi.com/ru/kalkulyator-kriptovalyut', 'Dzengi Buy', ARRAY['BYN', 'EUR', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":{"kind":"http_json","endpoint":"https://api-adapter.dzengi.com/api/v1/ticker/24hr","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":"/","success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, 'dzengi/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('dzengi', 'sell', 'https://dzengi.com/ru/kalkulyator-kriptovalyut', 'Dzengi Sell', ARRAY['BYN', 'EUR', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":{"kind":"http_json","endpoint":"https://api-adapter.dzengi.com/api/v1/ticker/24hr","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":"/","success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, 'dzengi/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('gate', 'buy', 'https://www.gate.io/', 'Gate.io Buy', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":{"kind":"http_json","endpoint":"https://api.gateio.ws/api/v4/spot/tickers","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/currency_pair","bid_pointer":"/highest_bid","ask_pointer":"/lowest_ask","symbol_remove":"_","success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Spot market estimate from Gate.io''s public API. Deposit, trade, and withdrawal require your Gate account.","steps":["Open the indicated Gate spot market and check the order book and account trading fee.","Confirm deposit and withdrawal availability for the selected network before transferring crypto."],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[]}'::JSONB, 'gate/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('gate', 'sell', 'https://www.gate.io/', 'Gate.io Sell', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":{"kind":"http_json","endpoint":"https://api.gateio.ws/api/v4/spot/tickers","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/currency_pair","bid_pointer":"/highest_bid","ask_pointer":"/lowest_ask","symbol_remove":"_","success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Spot market estimate from Gate.io''s public API. Deposit, trade, and withdrawal require your Gate account.","steps":["Open the indicated Gate spot market and check the order book and account trading fee.","Confirm deposit and withdrawal availability for the selected network before transferring crypto."],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[]}'::JSONB, 'gate/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('htx', 'buy', 'https://www.htx.com', 'HTX Buy', ARRAY['RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.htx.com/-/x/otc/v1/data/trade-market","method":"GET","headers":{},"asset_codes":{},"supported_assets":["USDT"],"supported_fiats":["RUB"],"payment_method_aliases":{"Ozon Bank":["Ozon"],"SBP":["SBP - Fast Bank Transfer"],"T-Bank":["Tinkoff"],"VTB":["VTB BANK"]},"timeout_ms":4000,"max_results":30,"page_size":10,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"acceptOrder":"-1","amount":"{{amount}}","blockType":"general","coinId":"2","country":"","currPage":"{{page}}","currency":"11","online":"1","payMethod":"0","range":"0","tradeType":"sell"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","item_conditions":[{"pointer":"/coinId","operator":"equals","value":"2"},{"pointer":"/currency","operator":"equals","value":"11"},{"pointer":"/tradeType","operator":"equals","value":"1"},{"pointer":"/id","operator":"non_empty","value":null}],"success_pointer":"/code","success_value":"200","success_missing_allowed":false,"error_pointer":"/message","offer":null},"sell":{"query":{"acceptOrder":"-1","amount":"{{amount}}","blockType":"general","coinId":"2","country":"","currPage":"{{page}}","currency":"11","online":"1","payMethod":"0","range":"0","tradeType":"buy"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","item_conditions":[{"pointer":"/coinId","operator":"equals","value":"2"},{"pointer":"/currency","operator":"equals","value":"11"},{"pointer":"/tradeType","operator":"equals","value":"0"},{"pointer":"/id","operator":"non_empty","value":null}],"success_pointer":"/code","success_value":"200","success_missing_allowed":false,"error_pointer":"/message","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":null,"asset_pointer":null,"price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/tradeCount","min_fiat_pointer":"/minTradeLimit","max_fiat_pointer":"/maxTradeLimit","payment_methods_pointer":"/payMethods","payment_method_value_pointer":"/name","payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/payTerm","advertiser_id_pointer":"/uid","advertiser_nickname_pointer":"/userName","advertiser_user_type_pointer":"/merchantLevel","merchant_conditions":[{"pointer":"/merchantLevel","operator":"truthy","value":null}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":false,"completed_orders_pointer":"/tradeMonthTimes","completion_rate_pointer":"/orderCompleteRate","positive_rate_pointer":null,"source_url_template":"https://www.htx.com/en-us/fiat-crypto/c2c-common/{{side}}-usdt-rub","source_url_is_exact":false,"advertiser_profile_url_template":null},"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"HTX P2P lists public USDT/RUB advertisements. Availability and eligibility can change.","steps":["Match the advertiser, price, limits and payment method on the HTX P2P market before creating an order."],"buy_steps":["Follow only the payment instructions in the active HTX order."],"sell_steps":["Confirm receipt in your own account before releasing crypto on HTX."],"links":[{"label":"HTX P2P","url":"https://www.htx.com/en-us/fiat-crypto/c2c-common/buy-usdt-rub"}],"review_sources":[]}'::JSONB, 'htx/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('htx', 'sell', 'https://www.htx.com', 'HTX Sell', ARRAY['RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.htx.com/-/x/otc/v1/data/trade-market","method":"GET","headers":{},"asset_codes":{},"supported_assets":["USDT"],"supported_fiats":["RUB"],"payment_method_aliases":{"Ozon Bank":["Ozon"],"SBP":["SBP - Fast Bank Transfer"],"T-Bank":["Tinkoff"],"VTB":["VTB BANK"]},"timeout_ms":4000,"max_results":30,"page_size":10,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"acceptOrder":"-1","amount":"{{amount}}","blockType":"general","coinId":"2","country":"","currPage":"{{page}}","currency":"11","online":"1","payMethod":"0","range":"0","tradeType":"sell"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","item_conditions":[{"pointer":"/coinId","operator":"equals","value":"2"},{"pointer":"/currency","operator":"equals","value":"11"},{"pointer":"/tradeType","operator":"equals","value":"1"},{"pointer":"/id","operator":"non_empty","value":null}],"success_pointer":"/code","success_value":"200","success_missing_allowed":false,"error_pointer":"/message","offer":null},"sell":{"query":{"acceptOrder":"-1","amount":"{{amount}}","blockType":"general","coinId":"2","country":"","currPage":"{{page}}","currency":"11","online":"1","payMethod":"0","range":"0","tradeType":"buy"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","item_conditions":[{"pointer":"/coinId","operator":"equals","value":"2"},{"pointer":"/currency","operator":"equals","value":"11"},{"pointer":"/tradeType","operator":"equals","value":"0"},{"pointer":"/id","operator":"non_empty","value":null}],"success_pointer":"/code","success_value":"200","success_missing_allowed":false,"error_pointer":"/message","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":null,"asset_pointer":null,"price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/tradeCount","min_fiat_pointer":"/minTradeLimit","max_fiat_pointer":"/maxTradeLimit","payment_methods_pointer":"/payMethods","payment_method_value_pointer":"/name","payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/payTerm","advertiser_id_pointer":"/uid","advertiser_nickname_pointer":"/userName","advertiser_user_type_pointer":"/merchantLevel","merchant_conditions":[{"pointer":"/merchantLevel","operator":"truthy","value":null}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":false,"completed_orders_pointer":"/tradeMonthTimes","completion_rate_pointer":"/orderCompleteRate","positive_rate_pointer":null,"source_url_template":"https://www.htx.com/en-us/fiat-crypto/c2c-common/{{side}}-usdt-rub","source_url_is_exact":false,"advertiser_profile_url_template":null},"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"HTX P2P lists public USDT/RUB advertisements. Availability and eligibility can change.","steps":["Match the advertiser, price, limits and payment method on the HTX P2P market before creating an order."],"buy_steps":["Follow only the payment instructions in the active HTX order."],"sell_steps":["Confirm receipt in your own account before releasing crypto on HTX."],"links":[{"label":"HTX P2P","url":"https://www.htx.com/en-us/fiat-crypto/c2c-common/buy-usdt-rub"}],"review_sources":[]}'::JSONB, 'htx/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('id-pay', 'buy', 'https://id-pay.ru/', 'ID Pay Buy', ARRAY['AMD', 'RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"ID Pay advertises commission-free transfers for supported corridors; confirm the live rate and any card or bank charges before sending.","docs_url":"https://id-pay.ru/tariff/"}'::JSONB, '{"description":"Check the live ID Pay conversion rate and transfer details before confirming.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"provider","url":"https://id-pay.ru/#feedback"}]}'::JSONB, 'id-pay/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('id-pay', 'sell', 'https://id-pay.ru/', 'ID Pay Sell', ARRAY['AMD', 'RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"ID Pay advertises commission-free transfers for supported corridors; confirm the live rate and any card or bank charges before sending.","docs_url":"https://id-pay.ru/tariff/"}'::JSONB, '{"description":"Check the live ID Pay conversion rate and transfer details before confirming.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"provider","url":"https://id-pay.ru/#feedback"}]}'::JSONB, 'id-pay/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('mexc', 'buy', 'https://www.mexc.com/buy-crypto/p2p', 'MEXC Buy', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.mexc.co/api/platform/p2p/api/market","method":"GET","headers":{"Accept":"application/json","Origin":"https://www.mexc.co","Referer":"https://www.mexc.co/en-NG/buy-crypto/p2p","X-Client":"WEB","X-Device-Id":"unknowndeviceid"},"asset_codes":{"BTC":"febc9973be4d4d53bb374476239eb219","ETH":"93c38b0169214f8689763ce9a63a73ff","USDC":"34309140878b4ae99f195ac091d49bab","USDT":"128f589271cb4951b03e71e6323eb7be"},"supported_assets":["ALL"],"payment_method_aliases":{"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Credo Bank":["CREDOBANK"],"Liberty Bank":["LIBERTYBANK"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":10000,"max_results":"infinite","page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"adOrderSort":"","adOrderSortField":"","adsType":"1","allowTrade":"false","amount":"{{amount}}","blockTrade":"false","certifiedMerchant":"false","coinId":"{{asset}}","countryCode":"","currency":"{{fiat}}","follow":"false","haveTrade":"false","page":"1","pageSize":"{{limit_number}}","payMethod":"","tradeType":"SELL"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"sell":{"query":{"adOrderSort":"","adOrderSortField":"","adsType":"1","allowTrade":"false","amount":"{{amount}}","blockTrade":"false","certifiedMerchant":"false","coinId":"{{asset}}","countryCode":"","currency":"{{fiat}}","follow":"false","haveTrade":"false","page":"1","pageSize":"{{limit_number}}","payMethod":"","tradeType":"BUY"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":"/currency","asset_pointer":"/coinName","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/availableQuantity","min_fiat_pointer":"/minTradeLimit","max_fiat_pointer":"/maxTradeLimit","payment_methods_pointer":"/payMethod","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/expirationTime","advertiser_id_pointer":"/merchant/memberId","advertiser_nickname_pointer":"/merchant/nickName","advertiser_user_type_pointer":"/merchant/merchantType","merchant_conditions":[{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"merchant"},{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"prime"},{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"legacy"},{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"biz"}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/merchantStatistics/doneLastMonthCount","completion_rate_pointer":"/merchantStatistics/thirtyDayCompletionRate","positive_rate_pointer":"/merchantStatistics/goodRate","source_url_template":"https://www.mexc.com/buy-crypto/p2p/{{side}}/{{asset}}/{{fiat}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.mexc.com/buy-crypto/user-info/{{item:/merchant/memberId}}","merchant_profile_url_template":"https://www.mexc.com/buy-crypto/merchant/{{item:/merchant/memberId}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.mexc.com/api/v3/ticker/bookTicker","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"MEXC P2P quotes can change. Match the advertisement in MEXC and follow the active order there.","steps":["Check the advertiser, advertisement ID, current price, limits, and payment method inside MEXC before creating an order."],"buy_steps":["Use only the payment details shown in the MEXC order. Mark the order paid only after the transfer succeeds and before the order expires."],"sell_steps":["Verify that payment arrived in your own bank or payment account before releasing crypto in MEXC; a screenshot or message is not proof of receipt."],"links":[{"label":"MEXC P2P","url":"https://www.mexc.com/buy-crypto/p2p"},{"label":"MEXC P2P safety guide","url":"https://www.mexc.com/support/article/p2p-trading-guide-365492233602906112"}],"review_sources":[]}'::JSONB, 'mexc/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('mexc', 'sell', 'https://www.mexc.com/buy-crypto/p2p', 'MEXC Sell', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.mexc.co/api/platform/p2p/api/market","method":"GET","headers":{"Accept":"application/json","Origin":"https://www.mexc.co","Referer":"https://www.mexc.co/en-NG/buy-crypto/p2p","X-Client":"WEB","X-Device-Id":"unknowndeviceid"},"asset_codes":{"BTC":"febc9973be4d4d53bb374476239eb219","ETH":"93c38b0169214f8689763ce9a63a73ff","USDC":"34309140878b4ae99f195ac091d49bab","USDT":"128f589271cb4951b03e71e6323eb7be"},"supported_assets":["ALL"],"payment_method_aliases":{"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Credo Bank":["CREDOBANK"],"Liberty Bank":["LIBERTYBANK"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":10000,"max_results":"infinite","page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"adOrderSort":"","adOrderSortField":"","adsType":"1","allowTrade":"false","amount":"{{amount}}","blockTrade":"false","certifiedMerchant":"false","coinId":"{{asset}}","countryCode":"","currency":"{{fiat}}","follow":"false","haveTrade":"false","page":"1","pageSize":"{{limit_number}}","payMethod":"","tradeType":"SELL"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"sell":{"query":{"adOrderSort":"","adOrderSortField":"","adsType":"1","allowTrade":"false","amount":"{{amount}}","blockTrade":"false","certifiedMerchant":"false","coinId":"{{asset}}","countryCode":"","currency":"{{fiat}}","follow":"false","haveTrade":"false","page":"1","pageSize":"{{limit_number}}","payMethod":"","tradeType":"BUY"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":"/currency","asset_pointer":"/coinName","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/availableQuantity","min_fiat_pointer":"/minTradeLimit","max_fiat_pointer":"/maxTradeLimit","payment_methods_pointer":"/payMethod","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/expirationTime","advertiser_id_pointer":"/merchant/memberId","advertiser_nickname_pointer":"/merchant/nickName","advertiser_user_type_pointer":"/merchant/merchantType","merchant_conditions":[{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"merchant"},{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"prime"},{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"legacy"},{"pointer":"/merchant/merchantType","operator":"equals_ci","value":"biz"}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/merchantStatistics/doneLastMonthCount","completion_rate_pointer":"/merchantStatistics/thirtyDayCompletionRate","positive_rate_pointer":"/merchantStatistics/goodRate","source_url_template":"https://www.mexc.com/buy-crypto/p2p/{{side}}/{{asset}}/{{fiat}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.mexc.com/buy-crypto/user-info/{{item:/merchant/memberId}}","merchant_profile_url_template":"https://www.mexc.com/buy-crypto/merchant/{{item:/merchant/memberId}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://api.mexc.com/api/v3/ticker/bookTicker","method":"GET","headers":{},"query":{},"request_json":null,"timeout_ms":10000,"items_pointer":null,"symbol_pointer":"/symbol","bid_pointer":"/bidPrice","ask_pointer":"/askPrice","symbol_remove":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"MEXC P2P quotes can change. Match the advertisement in MEXC and follow the active order there.","steps":["Check the advertiser, advertisement ID, current price, limits, and payment method inside MEXC before creating an order."],"buy_steps":["Use only the payment details shown in the MEXC order. Mark the order paid only after the transfer succeeds and before the order expires."],"sell_steps":["Verify that payment arrived in your own bank or payment account before releasing crypto in MEXC; a screenshot or message is not proof of receipt."],"links":[{"label":"MEXC P2P","url":"https://www.mexc.com/buy-crypto/p2p"},{"label":"MEXC P2P safety guide","url":"https://www.mexc.com/support/article/p2p-trading-guide-365492233602906112"}],"review_sources":[]}'::JSONB, 'mexc/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('near-intents', 'buy', 'https://1click.chaindefuser.com', 'NEAR Intents Buy', ARRAY['BTC', 'DAI', 'ETH', 'NEAR', 'SOL', 'USDC', 'USDT', 'XRP']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"Fees and the guaranteed output are returned by each live NEAR Intents quote and may differ from other providers.","docs_url":"https://docs.near-intents.org/near-intents"}'::JSONB, '{"description":"Eligible swaps can be funded in Pay3Flow from Ethereum, NEAR, or TRON wallets. Check the fresh NEAR Intents quote and destination before confirming the deposit in your wallet.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"trustpilot","url":"https://www.trustpilot.com/review/near.com"}]}'::JSONB, 'near-intents/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('near-intents', 'sell', 'https://1click.chaindefuser.com', 'NEAR Intents Sell', ARRAY['BTC', 'DAI', 'ETH', 'NEAR', 'SOL', 'USDC', 'USDT', 'XRP']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"Fees and the guaranteed output are returned by each live NEAR Intents quote and may differ from other providers.","docs_url":"https://docs.near-intents.org/near-intents"}'::JSONB, '{"description":"Eligible swaps can be funded in Pay3Flow from Ethereum, NEAR, or TRON wallets. Check the fresh NEAR Intents quote and destination before confirming the deposit in your wallet.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"trustpilot","url":"https://www.trustpilot.com/review/near.com"}]}'::JSONB, 'near-intents/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('okx', 'buy', 'https://www.okx.com', 'OKX Buy', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.okx.com/v3/c2c/tradingOrders/books","method":"GET","headers":{"Origin":"https://www.okx.com","Referer":"https://www.okx.com/p2p-markets/"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"A-Bank":["A-Bank (CARD)"],"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank CenterCredit":["CenterCredit Bank"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Bereke Bank":["Bereke Bank"],"Credo Bank":["CREDOBANK"],"Eurasian Bank":["Eurasian Bank"],"ForteBank":["ForteBank"],"Freedom Bank":["Freedom Bank"],"Halyk Bank":["Halyk Bank"],"Jusan Bank":["Jysan Bank"],"Kaspi Bank":["Kaspi Bank"],"Liberty Bank":["LIBERTYBANK"],"Monobank":["Monobank (Card)"],"Oschadbank":["OschadBank (Card)"],"PUMB":["PUMB (CARD)"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"PrivatBank":["PrivatBank (CARD)","Privat Bank"],"Raiffeisen Bank Aval":["Raiffeisen Bank (CARD)"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"Sense Bank":["Sense SuperApp (CARD)"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"UkrSibbank":["Ukrsibbank"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":10000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"baseCurrency":"{{asset}}","isAbleFilter":"false","paymentMethod":"all","quoteCurrency":"{{fiat}}","showAlreadyTraded":"false","showFollow":"false","showTrade":"false","side":"sell","urlId":"0","userType":"all"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data/sell","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/detailMsg","offer":null},"sell":{"query":{"baseCurrency":"{{asset}}","isAbleFilter":"false","paymentMethod":"all","quoteCurrency":"{{fiat}}","showAlreadyTraded":"false","showFollow":"false","showTrade":"false","side":"buy","urlId":"0","userType":"all"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data/buy","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/detailMsg","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":"/quoteCurrency","asset_pointer":"/baseCurrency","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/availableAmount","min_fiat_pointer":"/quoteMinAmountPerOrder","max_fiat_pointer":"/quoteMaxAmountPerOrder","payment_methods_pointer":"/paymentMethods","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/paymentTimeoutMinutes","advertiser_id_pointer":"/publicUserId","advertiser_nickname_pointer":"/nickName","advertiser_user_type_pointer":"/userType","merchant_conditions":[{"pointer":"/isInstitution","operator":"truthy","value":null},{"pointer":"/merchantId","operator":"non_empty","value":null},{"pointer":"/userType","operator":"equals_ci","value":"merchant"}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/completedOrderQuantity","completion_rate_pointer":"/completedRate","positive_rate_pointer":"/posReviewPercentage","source_url_template":"https://www.okx.com/p2p-markets/{{fiat_lower}}/{{side}}-{{asset_lower}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.okx.com/p2p/ads-merchant?publicUserId={{item:/publicUserId}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://www.okx.com/api/v5/market/tickers","method":"GET","headers":{},"query":{"instType":"SPOT"},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/instId","bid_pointer":"/bidPx","ask_pointer":"/askPx","symbol_remove":"-","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg"},"futures":{"kind":"http_json","endpoint":"https://www.okx.com/api/v5/market/tickers","method":"GET","headers":{},"query":{"instType":"SWAP"},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/instId","bid_pointer":"/bidPx","ask_pointer":"/askPx","symbol_remove":"-","symbol_suffix_remove":"-SWAP","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg"},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"OKX P2P listings are estimates until the order is created. Check the current offer and available payment methods in OKX.","steps":["Match the advertiser nickname and advertisement ID, and check the order amount, rate, limits, and payment method in OKX."],"buy_steps":["Place the buy order in OKX. Follow the payment details in that order and confirm payment there only after you have sent it."],"sell_steps":["Place the sell order in OKX. Check receipt in your own payment account before releasing crypto in OKX."],"links":[{"label":"OKX P2P","url":"https://www.okx.com/p2p-markets/"}],"review_sources":[]}'::JSONB, 'okx/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('okx', 'sell', 'https://www.okx.com', 'OKX Sell', ARRAY['ALL']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p', 'exchanger']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://www.okx.com/v3/c2c/tradingOrders/books","method":"GET","headers":{"Origin":"https://www.okx.com","Referer":"https://www.okx.com/p2p-markets/"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"A-Bank":["A-Bank (CARD)"],"Alfa-Bank Belarus":["Alfa Bank Belarus","A-Bank"],"Bank CenterCredit":["CenterCredit Bank"],"Bank Dabrabyt":["Dabrabyt"],"Bank Reshenie":["Reshenie Bank"],"Bank of Georgia":["BankofGeorgia"],"Basisbank":["BASISBANK"],"Belagroprombank":["Agrobank","Belagroprom Bank"],"Bereke Bank":["Bereke Bank"],"Credo Bank":["CREDOBANK"],"Eurasian Bank":["Eurasian Bank"],"ForteBank":["ForteBank"],"Freedom Bank":["Freedom Bank"],"Halyk Bank":["Halyk Bank"],"Jusan Bank":["Jysan Bank"],"Kaspi Bank":["Kaspi Bank"],"Liberty Bank":["LIBERTYBANK"],"Monobank":["Monobank (Card)"],"Oschadbank":["OschadBank (Card)"],"PUMB":["PUMB (CARD)"],"Paritetbank":["Paritet Bank"],"Priorbank":["PriorBank"],"PrivatBank":["PrivatBank (CARD)","Privat Bank"],"Raiffeisen Bank Aval":["Raiffeisen Bank (CARD)"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"],"Sber Bank Belarus":["BPS-Sberbank","Sber Bank"],"Sberbank":["Sber"],"Sense Bank":["Sense SuperApp (CARD)"],"T-Bank":["Tinkoff","Tinkoff Bank"],"TBC Bank Georgia":["TBC Bank","TBCbank"],"Terabank":["terabank_ge"],"UkrSibbank":["Ukrsibbank"],"VTB Belarus":["VTB Bank Belarus","Bank VTB Belarus"]},"timeout_ms":10000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"baseCurrency":"{{asset}}","isAbleFilter":"false","paymentMethod":"all","quoteCurrency":"{{fiat}}","showAlreadyTraded":"false","showFollow":"false","showTrade":"false","side":"sell","urlId":"0","userType":"all"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data/sell","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/detailMsg","offer":null},"sell":{"query":{"baseCurrency":"{{asset}}","isAbleFilter":"false","paymentMethod":"all","quoteCurrency":"{{fiat}}","showAlreadyTraded":"false","showFollow":"false","showTrade":"false","side":"buy","urlId":"0","userType":"all"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/data/buy","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/detailMsg","offer":null},"offer":{"ad_id_pointer":"/id","fiat_pointer":"/quoteCurrency","asset_pointer":"/baseCurrency","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/availableAmount","min_fiat_pointer":"/quoteMinAmountPerOrder","max_fiat_pointer":"/quoteMaxAmountPerOrder","payment_methods_pointer":"/paymentMethods","payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/paymentTimeoutMinutes","advertiser_id_pointer":"/publicUserId","advertiser_nickname_pointer":"/nickName","advertiser_user_type_pointer":"/userType","merchant_conditions":[{"pointer":"/isInstitution","operator":"truthy","value":null},{"pointer":"/merchantId","operator":"non_empty","value":null},{"pointer":"/userType","operator":"equals_ci","value":"merchant"}],"verified_conditions":[],"merchant_default":false,"verified_default":false,"verified_from_merchant":true,"completed_orders_pointer":"/completedOrderQuantity","completion_rate_pointer":"/completedRate","positive_rate_pointer":"/posReviewPercentage","source_url_template":"https://www.okx.com/p2p-markets/{{fiat_lower}}/{{side}}-{{asset_lower}}","source_url_is_exact":false,"advertiser_profile_url_template":"https://www.okx.com/p2p/ads-merchant?publicUserId={{item:/publicUserId}}"},"rate_table":null},"market":{"kind":"http_json","endpoint":"https://www.okx.com/api/v5/market/tickers","method":"GET","headers":{},"query":{"instType":"SPOT"},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/instId","bid_pointer":"/bidPx","ask_pointer":"/askPx","symbol_remove":"-","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg"},"futures":{"kind":"http_json","endpoint":"https://www.okx.com/api/v5/market/tickers","method":"GET","headers":{},"query":{"instType":"SWAP"},"request_json":null,"timeout_ms":10000,"items_pointer":"/data","symbol_pointer":"/instId","bid_pointer":"/bidPx","ask_pointer":"/askPx","symbol_remove":"-","symbol_suffix_remove":"-SWAP","success_pointer":"/code","success_value":"0","success_missing_allowed":false,"error_pointer":"/msg"},"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"OKX P2P listings are estimates until the order is created. Check the current offer and available payment methods in OKX.","steps":["Match the advertiser nickname and advertisement ID, and check the order amount, rate, limits, and payment method in OKX."],"buy_steps":["Place the buy order in OKX. Follow the payment details in that order and confirm payment there only after you have sent it."],"sell_steps":["Place the sell order in OKX. Check receipt in your own payment account before releasing crypto in OKX."],"links":[{"label":"OKX P2P","url":"https://www.okx.com/p2p-markets/"}],"review_sources":[]}'::JSONB, 'okx/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('papa-change', 'buy', 'https://papa-change.biz/', 'Papa Change Buy', ARRAY['AED', 'CAD', 'EUR', 'KGS', 'KZT', 'RUB', 'TRY', 'UAH', 'USD', 'UZS']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":null,"futures":null,"bestchange":null,"papa_change":{"directions_endpoint":"https://api.papa-change.biz/users-directions/get-all-available","rates_endpoint":"https://api.papa-change.biz/exchange-rates-api/get-all","public_endpoint":"https://papa-change.biz/","timeout_ms":10000,"cache_ttl_ms":30000,"max_results":100}}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"The live rate includes Papa Change''s direction commission and public amount-tiered rate; payment-system and blockchain fees may still apply.","docs_url":"https://papa-change.biz/agreement"}'::JSONB, '{"description":"Check the current exchange amount and payout details in Papa Change.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"bestchange","url":"https://bestchange.biz/papa-change-exchanger"},{"kind":"provider","url":"https://papa-change.biz/#reviews"}]}'::JSONB, 'papa-change/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('papa-change', 'sell', 'https://papa-change.biz/', 'Papa Change Sell', ARRAY['AED', 'CAD', 'EUR', 'KGS', 'KZT', 'RUB', 'TRY', 'UAH', 'USD', 'UZS']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":null,"market":null,"futures":null,"bestchange":null,"papa_change":{"directions_endpoint":"https://api.papa-change.biz/users-directions/get-all-available","rates_endpoint":"https://api.papa-change.biz/exchange-rates-api/get-all","public_endpoint":"https://papa-change.biz/","timeout_ms":10000,"cache_ttl_ms":30000,"max_results":100}}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"The live rate includes Papa Change''s direction commission and public amount-tiered rate; payment-system and blockchain fees may still apply.","docs_url":"https://papa-change.biz/agreement"}'::JSONB, '{"description":"Check the current exchange amount and payout details in Papa Change.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"bestchange","url":"https://bestchange.biz/papa-change-exchanger"},{"kind":"provider","url":"https://papa-change.biz/#reviews"}]}'::JSONB, 'papa-change/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('pay3flow-otc', 'buy', 'https://pay3flow.lefine.pro/#/otc?market=EVER-USDT&side=buy', 'Pay3Flow OTC Buy', ARRAY['EVER', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"Pay3Flow OTC prices come directly from the best open advertisements in the EVER/USDT book. Each quote is backed by a single advertisement, so it fills only up to that advertisement''s remaining size. On-chain transfer fees for the EVER and USDT legs are paid by the traders and are not included in the advertised price.","docs_url":"https://pay3flow.lefine.pro/#/otc?market=EVER-USDT"}'::JSONB, '{"description":"Pay3Flow OTC matches you against the best live EVER/USDT advertisements on the Pay3Flow Everscale book. No order routing is needed: the offers are already on our own platform, so settlement starts the moment you accept one.","steps":["Review the best open EVER/USDT offers shown here; each one fills its own size, so a larger amount may need a bigger advertisement.","Open the offer, connect the wallets that hold your USDT (Ethereum ERC-20) and EVER (Everscale), and check the advertised price, wallet addresses and expiry.","Accept the advertisement and complete the two wallet-to-wallet transfers in the OTC terminal before the offer expires."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open the Pay3Flow OTC terminal","url":"https://pay3flow.lefine.pro/#/otc?market=EVER-USDT"}],"review_sources":[]}'::JSONB, 'pay3flow-otc/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('pay3flow-otc', 'sell', 'https://pay3flow.lefine.pro/#/otc?market=EVER-USDT&side=sell', 'Pay3Flow OTC Sell', ARRAY['EVER', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"Pay3Flow OTC prices come directly from the best open advertisements in the EVER/USDT book. Each quote is backed by a single advertisement, so it fills only up to that advertisement''s remaining size. On-chain transfer fees for the EVER and USDT legs are paid by the traders and are not included in the advertised price.","docs_url":"https://pay3flow.lefine.pro/#/otc?market=EVER-USDT"}'::JSONB, '{"description":"Pay3Flow OTC matches you against the best live EVER/USDT advertisements on the Pay3Flow Everscale book. No order routing is needed: the offers are already on our own platform, so settlement starts the moment you accept one.","steps":["Review the best open EVER/USDT offers shown here; each one fills its own size, so a larger amount may need a bigger advertisement.","Open the offer, connect the wallets that hold your USDT (Ethereum ERC-20) and EVER (Everscale), and check the advertised price, wallet addresses and expiry.","Accept the advertisement and complete the two wallet-to-wallet transfers in the OTC terminal before the offer expires."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open the Pay3Flow OTC terminal","url":"https://pay3flow.lefine.pro/#/otc?market=EVER-USDT"}],"review_sources":[]}'::JSONB, 'pay3flow-otc/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('rapira', 'buy', 'https://rapira.net', 'Rapira Buy', ARRAY['RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://api.rapira.net/otc/offers/page-query/v2","method":"GET","headers":{"Origin":"https://rapira.net","Referer":"https://rapira.net/ru/p2p/BUY?p=1"},"asset_codes":{},"supported_assets":["ALL"],"supported_fiats":["RUB"],"timeout_ms":10000,"max_results":"infinite","page_size":20,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"amount":"{{amount}}","externalCoinUnit":"{{fiat}}","internalCoinUnit":"{{asset}}","listingType":"RECOMMENDED","merchantSide":"SELL","pageNo":"{{page}}","pageSize":"{{limit}}","paymentIds":"","showOnlyEligible":"false","sortByNumberOfMutualOrders":"false"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/content","success_pointer":"/code","success_value":"0","success_missing_allowed":true,"error_pointer":"/message","offer":null},"sell":{"query":{"amount":"{{amount}}","externalCoinUnit":"{{fiat}}","internalCoinUnit":"{{asset}}","listingType":"RECOMMENDED","merchantSide":"BUY","pageNo":"{{page}}","pageSize":"{{limit}}","paymentIds":"","showOnlyEligible":"false","sortByNumberOfMutualOrders":"false"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/content","success_pointer":"/code","success_value":"0","success_missing_allowed":true,"error_pointer":"/message","offer":null},"offer":{"ad_id_pointer":"/advertiseId","fiat_pointer":"/externalCoinUnit","asset_pointer":"/internalCoinUnit","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/quantity","min_fiat_pointer":"/minLimit","max_fiat_pointer":"/maxLimit","payment_methods_pointer":"/paymentTypes","payment_method_value_pointer":"/paymentName","payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/timeLimit","advertiser_id_pointer":"/merchant/profileUid","advertiser_nickname_pointer":"/merchant/username","advertiser_user_type_pointer":"/merchant/p2pLevel","merchant_conditions":[],"verified_conditions":[{"pointer":"/merchant/p2pLevel","operator":"equals_ci","value":"verified"},{"pointer":"/merchant/p2pLevel","operator":"equals_ci","value":"trusted"},{"pointer":"/merchant/p2pLevel","operator":"equals_ci","value":"premium"}],"merchant_default":true,"verified_default":false,"verified_from_merchant":false,"completed_orders_pointer":"/merchant/totalTerminatedAfterAcceptCount","completion_rate_pointer":"/merchant/totalCompletedPercent","positive_rate_pointer":null,"source_url_template":"https://rapira.net/p2p?adId={{item:/advertiseId}}","source_url_is_exact":true,"advertiser_profile_url_template":"https://rapira.net/ru/p2p/profileUser?p=1&profileUid={{item:/merchant/profileUid}}&msp=1"},"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Rapira P2P offers are estimates until you open the active advertisement on Rapira.","steps":["Check the advertisement ID, rate, limits, and payment method in Rapira before placing an order."],"buy_steps":["Use only the payment details shown in the Rapira order and confirm the transfer there after sending it."],"sell_steps":["Check that payment has arrived in your own account before releasing crypto in Rapira."],"links":[{"label":"Rapira P2P","url":"https://rapira.net/p2p"}],"review_sources":[]}'::JSONB, 'rapira/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('rapira', 'sell', 'https://rapira.net', 'Rapira Sell', ARRAY['RUB']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['p2p']::TEXT[], '{"p2p":{"kind":"http_json","endpoint":"https://api.rapira.net/otc/offers/page-query/v2","method":"GET","headers":{"Origin":"https://rapira.net","Referer":"https://rapira.net/ru/p2p/BUY?p=1"},"asset_codes":{},"supported_assets":["ALL"],"supported_fiats":["RUB"],"timeout_ms":10000,"max_results":"infinite","page_size":20,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":null,"default_max_fiat":null,"default_available_asset":null,"auth":null,"buy":{"query":{"amount":"{{amount}}","externalCoinUnit":"{{fiat}}","internalCoinUnit":"{{asset}}","listingType":"RECOMMENDED","merchantSide":"SELL","pageNo":"{{page}}","pageSize":"{{limit}}","paymentIds":"","showOnlyEligible":"false","sortByNumberOfMutualOrders":"false"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/content","success_pointer":"/code","success_value":"0","success_missing_allowed":true,"error_pointer":"/message","offer":null},"sell":{"query":{"amount":"{{amount}}","externalCoinUnit":"{{fiat}}","internalCoinUnit":"{{asset}}","listingType":"RECOMMENDED","merchantSide":"BUY","pageNo":"{{page}}","pageSize":"{{limit}}","paymentIds":"","showOnlyEligible":"false","sortByNumberOfMutualOrders":"false"},"request_json":null,"amount_mode":"query_or_empty","items_pointer":"/content","success_pointer":"/code","success_value":"0","success_missing_allowed":true,"error_pointer":"/message","offer":null},"offer":{"ad_id_pointer":"/advertiseId","fiat_pointer":"/externalCoinUnit","asset_pointer":"/internalCoinUnit","price_pointer":"/price","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":"/quantity","min_fiat_pointer":"/minLimit","max_fiat_pointer":"/maxLimit","payment_methods_pointer":"/paymentTypes","payment_method_value_pointer":"/paymentName","payment_method_fallback_pointer":null,"pay_time_limit_pointer":"/timeLimit","advertiser_id_pointer":"/merchant/profileUid","advertiser_nickname_pointer":"/merchant/username","advertiser_user_type_pointer":"/merchant/p2pLevel","merchant_conditions":[],"verified_conditions":[{"pointer":"/merchant/p2pLevel","operator":"equals_ci","value":"verified"},{"pointer":"/merchant/p2pLevel","operator":"equals_ci","value":"trusted"},{"pointer":"/merchant/p2pLevel","operator":"equals_ci","value":"premium"}],"merchant_default":true,"verified_default":false,"verified_from_merchant":false,"completed_orders_pointer":"/merchant/totalTerminatedAfterAcceptCount","completion_rate_pointer":"/merchant/totalCompletedPercent","positive_rate_pointer":null,"source_url_template":"https://rapira.net/p2p?adId={{item:/advertiseId}}","source_url_is_exact":true,"advertiser_profile_url_template":"https://rapira.net/ru/p2p/profileUser?p=1&profileUid={{item:/merchant/profileUid}}&msp=1"},"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Rapira P2P offers are estimates until you open the active advertisement on Rapira.","steps":["Check the advertisement ID, rate, limits, and payment method in Rapira before placing an order."],"buy_steps":["Use only the payment details shown in the Rapira order and confirm the transfer there after sending it."],"sell_steps":["Check that payment has arrived in your own account before releasing crypto in Rapira."],"links":[{"label":"Rapira P2P","url":"https://rapira.net/p2p"}],"review_sources":[]}'::JSONB, 'rapira/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('relay', 'buy', 'https://relay.link/bridge', 'Relay Buy', ARRAY['ARB', 'ETH', 'USDC', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Indicative Relay swap and bridge quotes. Open Relay and verify both networks, token addresses, output and fees before proceeding.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[]}'::JSONB, 'relay/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('relay', 'sell', 'https://relay.link/bridge', 'Relay Sell', ARRAY['ARB', 'ETH', 'USDC', 'USDT']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{}'::JSONB, '{"description":"Indicative Relay swap and bridge quotes. Open Relay and verify both networks, token addresses, output and fees before proceeding.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[]}'::JSONB, 'relay/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('skylabs', 'buy', 'https://skylabs.world/', 'SkyLabs Buy', ARRAY['AMD', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY['Bank Transfer', 'EasyPay', 'SkyLabs ATM', 'Telcell']::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://api.skylabs.world/api/rate/all","method":"GET","headers":{"Origin":"https://skylabs.world","Referer":"https://skylabs.world/"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"Cash":["Cash USD","Cash Dollar","SkyLabs ATM"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"]},"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":1.0,"default_max_fiat":1000000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"endpoint":"https://api.skylabs.world/api/rate/{{asset}}/{{fiat}}/sell","query":{},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/status","success_value":"true","success_missing_allowed":false,"error_pointer":null,"offer":null},"sell":{"endpoint":"https://api.skylabs.world/api/rate/{{asset}}/{{fiat}}/buy","query":{},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/status","success_value":"true","success_missing_allowed":false,"error_pointer":null,"offer":null},"offer":{"ad_id_pointer":null,"fiat_pointer":null,"asset_pointer":null,"network_by_asset":{"SOL":"solana"},"price_pointer":"/result","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://skylabs.world/#rates","source_url_is_exact":false,"advertiser_profile_url_template":null},"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The effective Pay3Flow rate includes SkyLabs'' live cash-in/cash-out or bank commission, conversion adjustment, and the selected network''s published crypto withdrawal fee.","docs_url":"https://skylabs.world/#calc"}'::JSONB, '{"description":"Check the current SkyLabs rate and terminal availability before exchanging.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"yandex-maps","url":"https://yandex.com/maps/org/skylabs/6117289654/reviews/"}]}'::JSONB, 'skylabs/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('skylabs', 'sell', 'https://skylabs.world/', 'SkyLabs Sell', ARRAY['AMD', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY['Bank Transfer', 'EasyPay', 'SkyLabs ATM', 'Telcell']::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"kind":"http_json","market":"direct_exchange","endpoint":"https://api.skylabs.world/api/rate/all","method":"GET","headers":{"Origin":"https://skylabs.world","Referer":"https://skylabs.world/"},"asset_codes":{},"supported_assets":["ALL"],"payment_method_aliases":{"Cash":["Cash USD","Cash Dollar","SkyLabs ATM"],"SBP":["СБП","Система быстрых платежей","SBP Fast Payments","Faster Payments System Russia"]},"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":null,"asset_probe_amount":null,"default_min_fiat":1.0,"default_max_fiat":1000000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"endpoint":"https://api.skylabs.world/api/rate/{{asset}}/{{fiat}}/sell","query":{},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/status","success_value":"true","success_missing_allowed":false,"error_pointer":null,"offer":null},"sell":{"endpoint":"https://api.skylabs.world/api/rate/{{asset}}/{{fiat}}/buy","query":{},"request_json":null,"amount_mode":"query_or_empty","items_pointer":null,"success_pointer":"/status","success_value":"true","success_missing_allowed":false,"error_pointer":null,"offer":null},"offer":{"ad_id_pointer":null,"fiat_pointer":null,"asset_pointer":null,"network_by_asset":{"SOL":"solana"},"price_pointer":"/result","fiat_amount_pointer":null,"asset_amount_pointer":null,"price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://skylabs.world/#rates","source_url_is_exact":false,"advertiser_profile_url_template":null},"rate_table":null},"market":null,"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The effective Pay3Flow rate includes SkyLabs'' live cash-in/cash-out or bank commission, conversion adjustment, and the selected network''s published crypto withdrawal fee.","docs_url":"https://skylabs.world/#calc"}'::JSONB, '{"description":"Check the current SkyLabs rate and terminal availability before exchanging.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"yandex-maps","url":"https://yandex.com/maps/org/skylabs/6117289654/reviews/"}]}'::JSONB, 'skylabs/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('solunex', 'buy', 'https://solunex.ge/en', 'Solunex Buy', ARRAY['EUR', 'GEL', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY['Cash']::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The amount-specific calculator output includes Solunex''s commission. Confirm the final amount and any additional bank or blockchain charges with the office.","docs_url":"https://solunex.ge/en"}'::JSONB, '{"description":"Fiat exchanges settle in cash at the quoted Solunex office. Confirm the office, opening hours, network and final amount before travelling or sending funds. Account registration and AML/KYC checks are required to place an order with Solunex.","steps":["Open Solunex and select the office, currencies, networks and amount shown in the quote.","Complete Solunex''s account verification and confirm the current quote and office arrangements.","Follow the instructions issued by Solunex for your confirmed order."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open Solunex","url":"https://solunex.ge/en"}],"review_sources":[]}'::JSONB, 'solunex/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('solunex', 'sell', 'https://solunex.ge/en', 'Solunex Sell', ARRAY['EUR', 'GEL', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY['Cash']::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"The amount-specific calculator output includes Solunex''s commission. Confirm the final amount and any additional bank or blockchain charges with the office.","docs_url":"https://solunex.ge/en"}'::JSONB, '{"description":"Fiat exchanges settle in cash at the quoted Solunex office. Confirm the office, opening hours, network and final amount before travelling or sending funds. Account registration and AML/KYC checks are required to place an order with Solunex.","steps":["Open Solunex and select the office, currencies, networks and amount shown in the quote.","Complete Solunex''s account verification and confirm the current quote and office arrangements.","Follow the instructions issued by Solunex for your confirmed order."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open Solunex","url":"https://solunex.ge/en"}],"review_sources":[]}'::JSONB, 'solunex/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('symbiosis', 'buy', 'https://api.symbiosis.finance/crosschain/docs/', 'Symbiosis Buy', ARRAY['AVAX', 'BNB', 'BTC', 'ETH', 'GRAM', 'MATIC', 'SOL', 'TRX', 'USDC', 'USDT', 'XRP']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"Symbiosis returns route and network fees with each live cross-chain quote; final execution costs depend on the selected route and network.","docs_url":"https://api.symbiosis.finance/crosschain/docs/"}'::JSONB, '{"description":"Cross-chain swap estimate. Eligible routes can be signed with your connected wallet in Pay3Flow; otherwise open Symbiosis to execute the selected pair.","steps":["Connect the wallet that holds the source asset in the swap step, or open Symbiosis for routes without wallet execution.","Select the exact source and destination assets and networks shown in this route.","Check the amount received, slippage, provider fee, network fee, quote expiry, and the destination wallet address.","Submit the swap only after checking the network one more time, then wait for the destination transaction to complete."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open Symbiosis WebApp","url":"https://app.symbiosis.finance/"},{"label":"Symbiosis swap guide","url":"https://docs.symbiosis.finance/main-concepts/symbiosis-cross-chain-swaps"},{"label":"Symbiosis fees and troubleshooting","url":"https://docs.symbiosis.finance/user-guide-webapp/where-are-my-tokens-troubleshooting-guide"}],"review_sources":[{"kind":"trustpilot","url":"https://www.trustpilot.com/review/symbiosis.finance"}]}'::JSONB, 'symbiosis/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('symbiosis', 'sell', 'https://api.symbiosis.finance/crosschain/docs/', 'Symbiosis Sell', ARRAY['AVAX', 'BNB', 'BTC', 'ETH', 'GRAM', 'MATIC', 'SOL', 'TRX', 'USDC', 'USDT', 'XRP']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{}'::JSONB, '{}'::JSONB, '{"kind":"quote_dependent","description":"Symbiosis returns route and network fees with each live cross-chain quote; final execution costs depend on the selected route and network.","docs_url":"https://api.symbiosis.finance/crosschain/docs/"}'::JSONB, '{"description":"Cross-chain swap estimate. Eligible routes can be signed with your connected wallet in Pay3Flow; otherwise open Symbiosis to execute the selected pair.","steps":["Connect the wallet that holds the source asset in the swap step, or open Symbiosis for routes without wallet execution.","Select the exact source and destination assets and networks shown in this route.","Check the amount received, slippage, provider fee, network fee, quote expiry, and the destination wallet address.","Submit the swap only after checking the network one more time, then wait for the destination transaction to complete."],"buy_steps":[],"sell_steps":[],"links":[{"label":"Open Symbiosis WebApp","url":"https://app.symbiosis.finance/"},{"label":"Symbiosis swap guide","url":"https://docs.symbiosis.finance/main-concepts/symbiosis-cross-chain-swaps"},{"label":"Symbiosis fees and troubleshooting","url":"https://docs.symbiosis.finance/user-guide-webapp/where-are-my-tokens-troubleshooting-guide"}],"review_sources":[{"kind":"trustpilot","url":"https://www.trustpilot.com/review/symbiosis.finance"}]}'::JSONB, 'symbiosis/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('whitebird', 'buy', 'https://whitebird.io/', 'Whitebird Buy', ARRAY['BYN', 'EUR', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"all":true,"kind":"http_json","market":"direct_exchange","endpoint":"https://api.whitebird.io/api/v3/exchange/client/quote","method":"POST","headers":{"Accept":"application/json","Origin":"https://whitebird.io","Referer":"https://whitebird.io/exchanger"},"asset_codes":{"GRAM":"GRAM","TON":"GRAM","USDC":"USDC_ERC","USDT":"USDT_TRC"},"supported_assets":[],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":1000.0,"asset_probe_amount":1.0,"default_min_fiat":1.0,"default_max_fiat":1000000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{},"request_json":"{\"input\":{\"asset\":\"{{fiat}}\",\"type\":\"FIAT_PROVIDER\",\"amount\":\"{{amount}}\"},\"output\":{\"asset\":\"{{asset}}\",\"type\":\"CRYPTO_TRANSFER\"},\"merchantId\":\"11111111-1111-1111-1111-111111111111\"}","amount_mode":"fiat_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":"/input/asset","asset_pointer":"/output/asset","network_by_asset":{"GRAM":"ton","TON":"ton"},"price_pointer":null,"fiat_amount_pointer":"/input/amount","asset_amount_pointer":"/output/amount","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://whitebird.io/exchanger","source_url_is_exact":false,"advertiser_profile_url_template":null}},"sell":{"query":{},"request_json":"{\"input\":{\"asset\":\"{{asset}}\",\"type\":\"CRYPTO_TRANSFER\",\"amount\":\"{{amount}}\"},\"output\":{\"asset\":\"{{fiat}}\",\"type\":\"FIAT_PROVIDER\"},\"merchantId\":\"11111111-1111-1111-1111-111111111111\"}","amount_mode":"asset_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":"/output/asset","asset_pointer":"/input/asset","network_by_asset":{"GRAM":"ton","TON":"ton"},"price_pointer":null,"fiat_amount_pointer":"/output/amount","asset_amount_pointer":"/input/amount","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://whitebird.io/exchanger","source_url_is_exact":false,"advertiser_profile_url_template":null}},"offer":null,"rate_table":null},"market":{"kind":"http_json","endpoint":"https://market-data-service.whitebird.io/api/v1/market/orderbook","method":"GET","headers":{},"query":{"limit":"1","symbol":"{{asset}}"},"symbols":["BTCUSDT","ETHUSDT","SOLUSDT","BNBUSDT","TRXUSDT","LINKUSDT","UNIUSDT","AAVEUSDT","GRAMUSDT","PAXGUSDT","XAUTUSDT"],"request_json":null,"timeout_ms":10000,"items_pointer":"/result","symbol_pointer":"/symbol","bid_pointer":"/bids/0/0","ask_pointer":"/asks/0/0","symbol_remove":null,"success_pointer":"/retCode","success_value":"0","success_missing_allowed":false,"error_pointer":"/retMsg"},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"Fiat exchange estimates use Whitebird''s final quoted input and output amounts, including fees returned by its quote API. Spot estimates use live bid/ask prices; trading, deposit and withdrawal fees are not included and must be checked on Whitebird.","docs_url":"https://whitebird.io/exchanger"}'::JSONB, '{"description":"Open Whitebird and check the final exchange details before continuing.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"otzovik","url":"https://otzovik.com/reviews/whitebird_io-krupneyshaya_legalnaya_kriptoplatforma/"},{"kind":"forum","url":"https://forum.bits.media/index.php?/topic/175604-whitebirdio/"}]}'::JSONB, 'whitebird/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)
VALUES ('whitebird', 'sell', 'https://whitebird.io/', 'Whitebird Sell', ARRAY['BYN', 'EUR', 'RUB', 'USD']::TEXT[], ARRAY[]::TEXT[], ARRAY[]::TEXT[], ARRAY['exchanger']::TEXT[], '{"p2p":{"all":true,"kind":"http_json","market":"direct_exchange","endpoint":"https://api.whitebird.io/api/v3/exchange/client/quote","method":"POST","headers":{"Accept":"application/json","Origin":"https://whitebird.io","Referer":"https://whitebird.io/exchanger"},"asset_codes":{"GRAM":"GRAM","TON":"GRAM","USDC":"USDC_ERC","USDT":"USDT_TRC"},"supported_assets":[],"timeout_ms":5000,"max_results":null,"page_size":null,"fiat_probe_amount":1000.0,"asset_probe_amount":1.0,"default_min_fiat":1.0,"default_max_fiat":1000000000.0,"default_available_asset":1000000000.0,"auth":null,"buy":{"query":{},"request_json":"{\"input\":{\"asset\":\"{{fiat}}\",\"type\":\"FIAT_PROVIDER\",\"amount\":\"{{amount}}\"},\"output\":{\"asset\":\"{{asset}}\",\"type\":\"CRYPTO_TRANSFER\"},\"merchantId\":\"11111111-1111-1111-1111-111111111111\"}","amount_mode":"fiat_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":"/input/asset","asset_pointer":"/output/asset","network_by_asset":{"GRAM":"ton","TON":"ton"},"price_pointer":null,"fiat_amount_pointer":"/input/amount","asset_amount_pointer":"/output/amount","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://whitebird.io/exchanger","source_url_is_exact":false,"advertiser_profile_url_template":null}},"sell":{"query":{},"request_json":"{\"input\":{\"asset\":\"{{asset}}\",\"type\":\"CRYPTO_TRANSFER\",\"amount\":\"{{amount}}\"},\"output\":{\"asset\":\"{{fiat}}\",\"type\":\"FIAT_PROVIDER\"},\"merchantId\":\"11111111-1111-1111-1111-111111111111\"}","amount_mode":"asset_probe","items_pointer":null,"success_pointer":null,"success_value":null,"success_missing_allowed":false,"error_pointer":null,"offer":{"ad_id_pointer":null,"fiat_pointer":"/output/asset","asset_pointer":"/input/asset","network_by_asset":{"GRAM":"ton","TON":"ton"},"price_pointer":null,"fiat_amount_pointer":"/output/amount","asset_amount_pointer":"/input/amount","price_inverted":false,"available_asset_pointer":null,"min_fiat_pointer":null,"max_fiat_pointer":null,"payment_methods_pointer":null,"payment_method_value_pointer":null,"payment_method_fallback_pointer":null,"pay_time_limit_pointer":null,"advertiser_id_pointer":null,"advertiser_nickname_pointer":null,"advertiser_user_type_pointer":null,"merchant_conditions":[],"verified_conditions":[],"merchant_default":true,"verified_default":true,"verified_from_merchant":false,"completed_orders_pointer":null,"completion_rate_pointer":null,"positive_rate_pointer":null,"source_url_template":"https://whitebird.io/exchanger","source_url_is_exact":false,"advertiser_profile_url_template":null}},"offer":null,"rate_table":null},"market":{"kind":"http_json","endpoint":"https://market-data-service.whitebird.io/api/v1/market/orderbook","method":"GET","headers":{},"query":{"limit":"1","symbol":"{{asset}}"},"symbols":["BTCUSDT","ETHUSDT","SOLUSDT","BNBUSDT","TRXUSDT","LINKUSDT","UNIUSDT","AAVEUSDT","GRAMUSDT","PAXGUSDT","XAUTUSDT"],"request_json":null,"timeout_ms":10000,"items_pointer":"/result","symbol_pointer":"/symbol","bid_pointer":"/bids/0/0","ask_pointer":"/asks/0/0","symbol_remove":null,"success_pointer":"/retCode","success_value":"0","success_missing_allowed":false,"error_pointer":"/retMsg"},"futures":null,"bestchange":null}'::JSONB, '{}'::JSONB, '{"kind":"included_in_quote","description":"Fiat exchange estimates use Whitebird''s final quoted input and output amounts, including fees returned by its quote API. Spot estimates use live bid/ask prices; trading, deposit and withdrawal fees are not included and must be checked on Whitebird.","docs_url":"https://whitebird.io/exchanger"}'::JSONB, '{"description":"Open Whitebird and check the final exchange details before continuing.","steps":[],"buy_steps":[],"sell_steps":[],"links":[],"review_sources":[{"kind":"otzovik","url":"https://otzovik.com/reviews/whitebird_io-krupneyshaya_legalnaya_kriptoplatforma/"},{"kind":"forum","url":"https://forum.bits.media/index.php?/topic/175604-whitebirdio/"}]}'::JSONB, 'whitebird/Providerfile')
ON CONFLICT (slug, operation) DO UPDATE SET
source_url = EXCLUDED.source_url,
name = EXCLUDED.name,
currencies = EXCLUDED.currencies,
currency_exceptions = EXCLUDED.currency_exceptions,
banks = EXCLUDED.banks,
exchange_methods = EXCLUDED.exchange_methods,
adapter = EXCLUDED.adapter,
workflow = EXCLUDED.workflow,
fee_model = EXCLUDED.fee_model,
guidance = EXCLUDED.guidance,
source_file = EXCLUDED.source_file,
updated_at = now();


DELETE FROM banks
 WHERE picker_visible
   AND source_file LIKE '%/Providerfile'
   AND method_id NOT IN ('ru-sbp', 'global-usd-cash', 'am-amd-cash', 'ru-rub-cash', 'by-byn-cash', 'ua-uah-cash', 'kz-kzt-cash', 'ge-gel-cash', 'ge-eur-cash', 'currency-gel', 'currency-eur', 'currency-amd', 'currency-rub', 'currency-usd', 'currency-byn', 'currency-uah', 'currency-kzt', 'am-ameriabank-usd-account', 'am-ameriabank', 'am-idbank-usd-account', 'am-idbank', 'am-acba-usd-account', 'am-acba', 'am-ardshinbank-usd-account', 'am-ardshinbank', 'am-inecobank-usd-account', 'am-inecobank', 'am-evocabank-usd-account', 'am-evocabank', 'am-vtb-usd-account', 'am-vtb', 'ru-sberbank', 'ru-tbank', 'ru-tbank-usd-account', 'ru-alfabank', 'ru-vtb', 'ru-gazprombank', 'ru-raiffeisen', 'ru-ozon', 'by-belarusbank', 'by-belagroprombank', 'by-priorbank', 'by-belinvestbank', 'by-alfabank', 'by-belgazprombank', 'by-sberbank', 'by-belveb', 'by-mtbank', 'by-vtb', 'by-dabrabyt', 'by-technobank', 'by-btk', 'by-bnb', 'by-bsb', 'by-paritetbank', 'by-bank-reshenie', 'by-statusbank', 'by-neobank', 'by-zepterbank', 'by-brrb', 'ua-privatbank', 'ua-monobank', 'ua-oschadbank', 'ua-pumb', 'ua-raiffeisen', 'ua-sense', 'ua-abank', 'ua-ukrsibbank', 'kz-kaspi', 'kz-halyk', 'kz-forte', 'kz-bcc', 'kz-freedom', 'kz-bereke', 'kz-jusan', 'kz-eurasian', 'ge-tbc', 'ge-tbc-usd-account', 'ge-tbc-eur-account', 'ge-bank-of-georgia', 'ge-bank-of-georgia-usd-account', 'ge-bank-of-georgia-eur-account', 'ge-liberty', 'ge-liberty-usd-account', 'ge-liberty-eur-account', 'ge-basisbank', 'ge-basisbank-usd-account', 'ge-basisbank-eur-account', 'ge-credo', 'ge-credo-usd-account', 'ge-credo-eur-account', 'ge-terabank', 'ge-terabank-usd-account', 'ge-terabank-eur-account', 'ge-silk', 'ge-silk-usd-account', 'ge-silk-eur-account', 'ge-procredit', 'ge-procredit-usd-account', 'ge-procredit-eur-account', 'ge-cartu', 'ge-cartu-usd-account', 'ge-cartu-eur-account', 'ge-halyk', 'ge-halyk-usd-account', 'ge-halyk-eur-account', 'ge-pasha', 'ge-pasha-usd-account', 'ge-pasha-eur-account', 'ge-isbank', 'ge-isbank-usd-account', 'ge-isbank-eur-account', 'ge-ziraat', 'ge-ziraat-usd-account', 'ge-ziraat-eur-account', 'ge-vtb', 'ge-paysera', 'ge-paysera-usd-account', 'ge-paysera-eur-account', 'ge-hash', 'ge-hash-usd-account', 'ge-hash-eur-account', 'ge-pave', 'ge-pave-usd-account', 'ge-pave-eur-account', 'ge-neo', 'global-usdt', 'global-usdc', 'global-btc', 'global-eth', 'global-bnb', 'global-sol', 'global-trx', 'global-10set', 'global-acnon', 'global-ton', 'global-aave', 'global-aixbt', 'global-aevo', 'global-ab', 'global-ever', 'global-doge', 'global-ltc', 'global-dai', 'global-fdusd', 'global-xrp', 'global-ada', 'global-dot', 'global-link', 'global-avax', 'global-matic', 'global-bch', 'global-near', 'global-apt', 'global-atom', 'global-uni', 'global-sui');

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-sbp', 'ru-sbp', 'SBP / СБП', 'both', 'RU', 'RUB', '', '', '', 'enabled', 'bank', '#21a038', 'SBP', true, NULL, 'SBP', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-usd-cash', 'global-usd-cash', 'Cash USD', 'both', 'GLOBAL', 'USD', '', '', '', 'enabled', 'cash', '#168451', '$', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-amd-cash', 'am-amd-cash', 'Cash AMD', 'both', 'AM', 'AMD', '', '', '', 'enabled', 'cash', '#6d2c91', '֏', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-rub-cash', 'ru-rub-cash', 'Cash RUB', 'both', 'RU', 'RUB', '', '', '', 'enabled', 'cash', '#21a038', '₽', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-byn-cash', 'by-byn-cash', 'Cash BYN', 'both', 'BY', 'BYN', '', '', '', 'enabled', 'cash', '#006b3f', 'Br', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-uah-cash', 'ua-uah-cash', 'Cash UAH', 'both', 'UA', 'UAH', '', '', '', 'enabled', 'cash', '#0057b7', '₴', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-kzt-cash', 'kz-kzt-cash', 'Cash KZT', 'both', 'KZ', 'KZT', '', '', '', 'enabled', 'cash', '#00a3e0', '₸', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-gel-cash', 'ge-gel-cash', 'Cash GEL', 'both', 'GE', 'GEL', '', '', '', 'enabled', 'cash', '#42614f', '₾', true, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-eur-cash', 'ge-eur-cash', 'Cash EUR', 'both', 'GE', 'EUR', '', '', '', 'enabled', 'cash', '#42614f', '€', false, NULL, 'Cash', 'cash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-gel', 'currency-gel', 'Georgian lari', 'both', 'GE', 'GEL', '', '', '', 'enabled', 'currency', '#42614f', '₾', false, NULL, 'GEL', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-eur', 'currency-eur', 'Euro', 'both', 'GLOBAL', 'EUR', '', '', '', 'enabled', 'currency', '#42614f', '€', false, NULL, 'EUR', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-amd', 'currency-amd', 'Armenian dram', 'both', 'AM', 'AMD', '', '', '', 'enabled', 'currency', '#6d2c91', '֏', false, NULL, 'AMD', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-rub', 'currency-rub', 'Russian ruble', 'both', 'RU', 'RUB', '', '', '', 'enabled', 'currency', '#21a038', '₽', false, NULL, 'RUB', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-usd', 'currency-usd', 'US dollar', 'both', 'GLOBAL', 'USD', '', '', '', 'enabled', 'currency', '#168451', '$', false, NULL, 'USD', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-byn', 'currency-byn', 'Belarusian ruble', 'both', 'BY', 'BYN', '', '', '', 'enabled', 'currency', '#006b3f', 'Br', false, NULL, 'BYN', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-uah', 'currency-uah', 'Ukrainian hryvnia', 'both', 'UA', 'UAH', '', '', '', 'enabled', 'currency', '#0057b7', '₴', false, NULL, 'UAH', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('currency-kzt', 'currency-kzt', 'Kazakhstani tenge', 'both', 'KZ', 'KZT', '', '', '', 'enabled', 'currency', '#00a3e0', '₸', false, NULL, 'KZT', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-ameriabank-usd-account', 'am-ameriabank-usd-account', 'Ameriabank', 'both', 'AM', 'USD', '', '/icons/assets/ameriabank-green.png', '', 'enabled', 'bank', '#6d2c91', 'AM', true, 0, 'Ameriabank', 'ameriabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-ameriabank', 'am-ameriabank', 'Ameriabank', 'both', 'AM', 'AMD', '', '/icons/assets/ameriabank-green.png', '', 'enabled', 'bank', '#6d2c91', 'AM', true, 0, 'Ameriabank', 'ameriabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-idbank-usd-account', 'am-idbank-usd-account', 'IDBank', 'both', 'AM', 'USD', '', '/icons/assets/idbank.png', '', 'enabled', 'bank', '#21a366', 'ID', true, 0.75, 'IDBank', 'idbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-idbank', 'am-idbank', 'IDBank', 'both', 'AM', 'AMD', '', '/icons/assets/idbank.png', '', 'enabled', 'bank', '#21a366', 'ID', true, 0.75, 'IDBank', 'idbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-acba-usd-account', 'am-acba-usd-account', 'ACBA Bank', 'both', 'AM', 'USD', '', '/icons/assets/acba.png', '', 'enabled', 'bank', '#ef7f1a', 'AC', true, 0, 'ACBA', 'acba', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-acba', 'am-acba', 'ACBA Bank', 'both', 'AM', 'AMD', '', '/icons/assets/acba.png', '', 'enabled', 'bank', '#ef7f1a', 'AC', true, 0, 'ACBA', 'acba', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-ardshinbank-usd-account', 'am-ardshinbank-usd-account', 'Ardshinbank', 'both', 'AM', 'USD', '', '/icons/assets/ardshinbank.png', '', 'enabled', 'bank', '#0877bd', 'AR', false, NULL, 'Ardshinbank', 'ardshinbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-ardshinbank', 'am-ardshinbank', 'Ardshinbank', 'both', 'AM', 'AMD', '', '/icons/assets/ardshinbank.png', '', 'enabled', 'bank', '#0877bd', 'AR', false, NULL, 'Ardshinbank', 'ardshinbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-inecobank-usd-account', 'am-inecobank-usd-account', 'Inecobank', 'both', 'AM', 'USD', '', '/icons/assets/inecobank.png', '', 'enabled', 'bank', '#263f91', 'IN', false, 0.75, 'Inecobank', 'inecobank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-inecobank', 'am-inecobank', 'Inecobank', 'both', 'AM', 'AMD', '', '/icons/assets/inecobank.png', '', 'enabled', 'bank', '#263f91', 'IN', false, 0.75, 'Inecobank', 'inecobank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-evocabank-usd-account', 'am-evocabank-usd-account', 'Evocabank', 'both', 'AM', 'USD', '', '/icons/assets/evocabank.png', '', 'enabled', 'bank', '#111827', 'EV', false, NULL, 'Evocabank', 'evocabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-evocabank', 'am-evocabank', 'Evocabank', 'both', 'AM', 'AMD', '', '/icons/assets/evocabank.png', '', 'enabled', 'bank', '#111827', 'EV', false, NULL, 'Evocabank', 'evocabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-vtb-usd-account', 'am-vtb-usd-account', 'VTB Armenia', 'both', 'AM', 'USD', '', '/icons/assets/vtb.webp', '', 'enabled', 'bank', '#0a52bd', 'VT', false, NULL, 'VTB', 'vtb-armenia', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('am-vtb', 'am-vtb', 'VTB Armenia', 'both', 'AM', 'AMD', '', '/icons/assets/vtb.webp', '', 'enabled', 'bank', '#0a52bd', 'VT', false, NULL, 'VTB', 'vtb-armenia', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-sberbank', 'ru-sberbank', 'Sberbank', 'both', 'RU', 'RUB', '', '/icons/assets/sberbank.webp', '', 'enabled', 'bank', '#21a038', 'SB', true, NULL, 'Sberbank', 'sberbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-tbank', 'ru-tbank', 'T-Bank', 'both', 'RU', 'RUB', '', '/icons/assets/tbank.webp', '', 'enabled', 'bank', '#ffdd2d', 'TB', true, NULL, 'T-Bank', 'tbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-tbank-usd-account', 'ru-tbank-usd-account', 'T-Bank', 'both', 'RU', 'USD', '', '/icons/assets/tbank.webp', '', 'enabled', 'bank', '#ffdd2d', 'TB', true, NULL, 'T-Bank', 'tbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-alfabank', 'ru-alfabank', 'Alfa-Bank', 'both', 'RU', 'RUB', '', '/icons/assets/alfabank.webp', '', 'enabled', 'bank', '#ef3124', 'AB', true, NULL, 'Alfa-Bank', 'alfabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-vtb', 'ru-vtb', 'VTB', 'both', 'RU', 'RUB', '', '/icons/assets/vtb.webp', '', 'enabled', 'bank', '#0a52bd', 'VT', false, NULL, 'VTB', 'vtb', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-gazprombank', 'ru-gazprombank', 'Gazprombank', 'both', 'RU', 'RUB', '', '/icons/assets/gazprombank.webp', '', 'enabled', 'bank', '#006db7', 'GP', false, NULL, 'Gazprombank', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-raiffeisen', 'ru-raiffeisen', 'Raiffeisenbank', 'both', 'RU', 'RUB', '', '/icons/assets/raiffeisenbank.webp', '', 'enabled', 'bank', '#ffe500', 'RB', false, NULL, 'Raiffeisenbank', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ru-ozon', 'ru-ozon', 'Ozon Bank', 'both', 'RU', 'RUB', '', '/icons/assets/ozonbank.webp', '', 'enabled', 'bank', '#005bff', 'OZ', false, NULL, 'Ozon Bank', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-belarusbank', 'by-belarusbank', 'Belarusbank', 'both', 'BY', 'BYN', 'belarusbank.by', '/icons/assets/belarusbank.webp', '', 'enabled', 'bank', '#006b3f', 'BB', true, NULL, 'Belarusbank', 'belarusbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-belagroprombank', 'by-belagroprombank', 'Belagroprombank', 'both', 'BY', 'BYN', 'belapb.by', '/icons/assets/belagroprombank.png', '', 'enabled', 'bank', '#f58220', 'BA', true, NULL, 'Belagroprombank', 'belagroprombank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-priorbank', 'by-priorbank', 'Priorbank', 'both', 'BY', 'BYN', 'priorbank.by', '/icons/assets/priorbank.jpg', '', 'enabled', 'bank', '#ffed00', 'PB', true, NULL, 'Priorbank', 'priorbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-belinvestbank', 'by-belinvestbank', 'Belinvestbank', 'both', 'BY', 'BYN', 'belinvestbank.by', '/icons/assets/belinvestbank.jpg', '', 'enabled', 'bank', '#009b77', 'BI', false, NULL, 'Belinvestbank', 'belinvestbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-alfabank', 'by-alfabank', 'Alfa-Bank', 'both', 'BY', 'BYN', 'alfabank.by', '/icons/assets/alfabank.webp', '', 'enabled', 'bank', '#ef3124', 'AB', true, NULL, 'Alfa-Bank Belarus', 'alfabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-belgazprombank', 'by-belgazprombank', 'Belgazprombank', 'both', 'BY', 'BYN', 'belgazprombank.by', '/icons/assets/belgazprombank.png', '', 'enabled', 'bank', '#0079c2', 'BG', true, NULL, 'Belgazprombank', 'belgazprombank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-sberbank', 'by-sberbank', 'Sberbank', 'both', 'BY', 'BYN', 'sber-bank.by', '/icons/assets/sberbank.webp', '', 'enabled', 'bank', '#21a038', 'SB', true, NULL, 'Sber Bank Belarus', 'sberbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-belveb', 'by-belveb', 'Bank BelVEB', 'both', 'BY', 'BYN', 'belveb.by', '/icons/assets/belveb.jpg', '', 'enabled', 'bank', '#006fb9', 'BV', false, NULL, 'Bank BelVEB', 'belveb', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-mtbank', 'by-mtbank', 'MTBank', 'both', 'BY', 'BYN', 'mtbank.by', '/icons/assets/mtbank.svg', '', 'enabled', 'bank', '#004ea3', 'MT', true, NULL, 'MTBank', 'mtbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-vtb', 'by-vtb', 'VTB', 'both', 'BY', 'BYN', 'vtb-bank.by', '/icons/assets/vtb.webp', '', 'enabled', 'bank', '#0a52bd', 'VT', true, NULL, 'VTB Belarus', 'vtb', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-dabrabyt', 'by-dabrabyt', 'Bank Dabrabyt', 'both', 'BY', 'BYN', 'bankdabrabyt.by', '/icons/assets/dabrabyt.png', '', 'enabled', 'bank', '#00a651', 'DB', true, NULL, 'Bank Dabrabyt', 'dabrabyt', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-technobank', 'by-technobank', 'Technobank', 'both', 'BY', 'BYN', 'tb.by', '/icons/assets/technobank.png', '', 'enabled', 'bank', '#ed1c24', 'TB', true, NULL, 'Technobank', 'technobank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-btk', 'by-btk', 'BTK Bank', 'both', 'BY', 'BYN', 'btk.by', '/icons/assets/btk.png', '', 'enabled', 'bank', '#263f91', 'BT', false, NULL, 'BTK Bank', 'btk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-bnb', 'by-bnb', 'BNB Bank', 'both', 'BY', 'BYN', 'bnb.by', '/icons/assets/bnb-bank.jpg', '', 'enabled', 'bank', '#e31e24', 'BN', false, NULL, 'BNB Bank', 'bnb-bank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-bsb', 'by-bsb', 'BSB Bank', 'both', 'BY', 'BYN', 'bsb.by', '/icons/assets/bsb.webp', '', 'enabled', 'bank', '#e30613', 'BS', false, NULL, 'BSB Bank', 'bsb-bank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-paritetbank', 'by-paritetbank', 'Paritetbank', 'both', 'BY', 'BYN', 'paritetbank.by', '/icons/assets/paritetbank.jpg', '', 'enabled', 'bank', '#0083ca', 'PA', true, NULL, 'Paritetbank', 'paritetbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-bank-reshenie', 'by-bank-reshenie', 'Bank Reshenie', 'both', 'BY', 'BYN', 'rbank.by', '/icons/assets/bank-reshenie.webp', '', 'enabled', 'bank', '#6b2d90', 'BR', true, NULL, 'Bank Reshenie', 'bank-reshenie', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-statusbank', 'by-statusbank', 'StatusBank', 'both', 'BY', 'BYN', 'statusbank.by', '/icons/assets/statusbank.png', '', 'enabled', 'bank', '#003b71', 'ST', false, NULL, 'StatusBank', 'statusbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-neobank', 'by-neobank', 'Neo Bank Asia', 'both', 'BY', 'BYN', 'neobank.by', '/icons/assets/neobank.png', '', 'enabled', 'bank', '#ff5a1f', 'NE', false, NULL, 'Neo Bank Asia', 'neo-bank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-zepterbank', 'by-zepterbank', 'Zepter Bank', 'both', 'BY', 'BYN', 'zepterbank.by', '/icons/assets/zepterbank.png', '', 'enabled', 'bank', '#8b1e3f', 'ZE', false, NULL, 'Zepter Bank', 'zepterbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('by-brrb', 'by-brrb', 'Bank of Growth and Business Development', 'both', 'BY', 'BYN', 'brrb.by', '/icons/assets/brrb.png', '', 'enabled', 'bank', '#005ca9', 'BR', false, NULL, 'BRRB Bank', 'brrb', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-privatbank', 'ua-privatbank', 'PrivatBank', 'both', 'UA', 'UAH', 'privatbank.ua', '/icons/assets/ua-privatbank.png', '', 'enabled', 'bank', '#4b9e40', 'PB', true, NULL, 'PrivatBank', 'privatbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-monobank', 'ua-monobank', 'monobank', 'both', 'UA', 'UAH', 'monobank.ua', '/icons/assets/ua-monobank.png', '', 'enabled', 'bank', '#1c1c1c', 'm', true, NULL, 'Monobank', 'monobank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-oschadbank', 'ua-oschadbank', 'Oschadbank', 'both', 'UA', 'UAH', 'oschadbank.ua', '/icons/assets/ua-oschadbank.png', '', 'enabled', 'bank', '#008b43', 'O', true, NULL, 'Oschadbank', 'oschadbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-pumb', 'ua-pumb', 'PUMB', 'both', 'UA', 'UAH', 'pumb.ua', '/icons/assets/ua-pumb.png', '', 'enabled', 'bank', '#ed1c24', 'P', true, NULL, 'PUMB', 'pumb', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-raiffeisen', 'ua-raiffeisen', 'Raiffeisen Bank', 'both', 'UA', 'UAH', 'raiffeisen.ua', '/icons/assets/ua-raiffeisen.png', '', 'enabled', 'bank', '#ffe500', 'R', false, NULL, 'Raiffeisen Bank Aval', 'raiffeisen-ua', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-sense', 'ua-sense', 'Sense Bank', 'both', 'UA', 'UAH', 'sensebank.com.ua', '/icons/assets/ua-sense.png', '', 'enabled', 'bank', '#f04e37', 'S', false, NULL, 'Sense Bank', 'sense-bank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-abank', 'ua-abank', 'A-Bank', 'both', 'UA', 'UAH', 'a-bank.com.ua', '/icons/assets/ua-abank.png', '', 'enabled', 'bank', '#ed1c24', 'A', false, NULL, 'A-Bank', 'a-bank-ua', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ua-ukrsibbank', 'ua-ukrsibbank', 'UkrSibbank', 'both', 'UA', 'UAH', 'ukrsibbank.com', '/icons/assets/ua-ukrsibbank.jpg', '', 'enabled', 'bank', '#0072bc', 'U', false, NULL, 'UkrSibbank', 'ukrsibbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-kaspi', 'kz-kaspi', 'Kaspi.kz', 'both', 'KZ', 'KZT', 'kaspi.kz', '/icons/assets/kz-kaspi.png', '', 'enabled', 'bank', '#f14635', 'K', true, NULL, 'Kaspi Bank', 'kaspi', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-halyk', 'kz-halyk', 'Halyk Bank', 'both', 'KZ', 'KZT', 'halykbank.kz', '/icons/assets/kz-halyk.png', '', 'enabled', 'bank', '#00883e', 'H', true, NULL, 'Halyk Bank', 'halyk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-forte', 'kz-forte', 'ForteBank', 'both', 'KZ', 'KZT', 'forte.kz', '/icons/assets/kz-forte.png', '', 'enabled', 'bank', '#ed1c24', 'F', false, NULL, 'ForteBank', 'forte', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-bcc', 'kz-bcc', 'Bank CenterCredit', 'both', 'KZ', 'KZT', 'bcc.kz', '/icons/assets/kz-bcc.png', '', 'enabled', 'bank', '#0072bc', 'BCC', false, NULL, 'Bank CenterCredit', 'centercredit', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-freedom', 'kz-freedom', 'Freedom Bank Kazakhstan', 'both', 'KZ', 'KZT', 'bankffin.kz', '/icons/assets/kz-freedom.png', '', 'enabled', 'bank', '#00a651', 'FB', false, NULL, 'Freedom Bank', 'freedom-kz', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-bereke', 'kz-bereke', 'Bereke Bank', 'both', 'KZ', 'KZT', 'berekebank.kz', '/icons/assets/kz-bereke.png', '', 'enabled', 'bank', '#00843d', 'B', false, NULL, 'Bereke Bank', 'bereke', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-jusan', 'kz-jusan', 'Jusan Bank', 'both', 'KZ', 'KZT', 'jusan.kz', '/icons/assets/kz-jusan.png', '', 'enabled', 'bank', '#542583', 'J', false, NULL, 'Jusan Bank', 'jusan', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('kz-eurasian', 'kz-eurasian', 'Eurasian Bank', 'both', 'KZ', 'KZT', 'eubank.kz', '/icons/assets/kz-eurasian.png', '', 'enabled', 'bank', '#004c97', 'E', false, NULL, 'Eurasian Bank', 'eurasian', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-tbc', 'ge-tbc', 'TBC Bank', 'both', 'GE', 'GEL', 'tbcbank.ge', '/icons/banks/ge-tbc.png', '', 'enabled', 'bank', '#42614f', 'TB', true, NULL, 'TBC Bank Georgia', 'ge-tbc', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-tbc-usd-account', 'ge-tbc-usd-account', 'TBC Bank', 'both', 'GE', 'USD', 'tbcbank.ge', '/icons/banks/ge-tbc.png', '', 'enabled', 'bank', '#42614f', 'TB', true, NULL, 'TBC Bank Georgia', 'ge-tbc', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-tbc-eur-account', 'ge-tbc-eur-account', 'TBC Bank', 'both', 'GE', 'EUR', 'tbcbank.ge', '/icons/banks/ge-tbc.png', '', 'enabled', 'bank', '#42614f', 'TB', true, NULL, 'TBC Bank Georgia', 'ge-tbc', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-bank-of-georgia', 'ge-bank-of-georgia', 'Bank of Georgia', 'both', 'GE', 'GEL', 'bog.ge', '/icons/banks/ge-bank-of-georgia.png', '', 'enabled', 'bank', '#42614f', 'BG', true, NULL, 'Bank of Georgia', 'ge-bank-of-georgia', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-bank-of-georgia-usd-account', 'ge-bank-of-georgia-usd-account', 'Bank of Georgia', 'both', 'GE', 'USD', 'bog.ge', '/icons/banks/ge-bank-of-georgia.png', '', 'enabled', 'bank', '#42614f', 'BG', true, NULL, 'Bank of Georgia', 'ge-bank-of-georgia', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-bank-of-georgia-eur-account', 'ge-bank-of-georgia-eur-account', 'Bank of Georgia', 'both', 'GE', 'EUR', 'bog.ge', '/icons/banks/ge-bank-of-georgia.png', '', 'enabled', 'bank', '#42614f', 'BG', true, NULL, 'Bank of Georgia', 'ge-bank-of-georgia', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-liberty', 'ge-liberty', 'Liberty Bank', 'both', 'GE', 'GEL', 'libertybank.ge', '/icons/banks/ge-liberty.png', '', 'enabled', 'bank', '#42614f', 'LB', true, NULL, 'Liberty Bank', 'ge-liberty', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-liberty-usd-account', 'ge-liberty-usd-account', 'Liberty Bank', 'both', 'GE', 'USD', 'libertybank.ge', '/icons/banks/ge-liberty.png', '', 'enabled', 'bank', '#42614f', 'LB', true, NULL, 'Liberty Bank', 'ge-liberty', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-liberty-eur-account', 'ge-liberty-eur-account', 'Liberty Bank', 'both', 'GE', 'EUR', 'libertybank.ge', '/icons/banks/ge-liberty.png', '', 'enabled', 'bank', '#42614f', 'LB', true, NULL, 'Liberty Bank', 'ge-liberty', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-basisbank', 'ge-basisbank', 'Basisbank', 'both', 'GE', 'GEL', 'bb.ge', '/icons/banks/ge-basisbank.png', '', 'enabled', 'bank', '#42614f', 'BB', false, NULL, 'Basisbank', 'ge-basisbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-basisbank-usd-account', 'ge-basisbank-usd-account', 'Basisbank', 'both', 'GE', 'USD', 'bb.ge', '/icons/banks/ge-basisbank.png', '', 'enabled', 'bank', '#42614f', 'BB', false, NULL, 'Basisbank', 'ge-basisbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-basisbank-eur-account', 'ge-basisbank-eur-account', 'Basisbank', 'both', 'GE', 'EUR', 'bb.ge', '/icons/banks/ge-basisbank.png', '', 'enabled', 'bank', '#42614f', 'BB', false, NULL, 'Basisbank', 'ge-basisbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-credo', 'ge-credo', 'Credo Bank', 'both', 'GE', 'GEL', 'credobank.ge', '/icons/banks/ge-credo.png', '', 'enabled', 'bank', '#42614f', 'CR', false, NULL, 'Credo Bank', 'ge-credo', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-credo-usd-account', 'ge-credo-usd-account', 'Credo Bank', 'both', 'GE', 'USD', 'credobank.ge', '/icons/banks/ge-credo.png', '', 'enabled', 'bank', '#42614f', 'CR', false, NULL, 'Credo Bank', 'ge-credo', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-credo-eur-account', 'ge-credo-eur-account', 'Credo Bank', 'both', 'GE', 'EUR', 'credobank.ge', '/icons/banks/ge-credo.png', '', 'enabled', 'bank', '#42614f', 'CR', false, NULL, 'Credo Bank', 'ge-credo', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-terabank', 'ge-terabank', 'Terabank', 'both', 'GE', 'GEL', 'terabank.ge', '/icons/banks/ge-terabank.png', '', 'enabled', 'bank', '#42614f', 'TE', false, NULL, 'Terabank', 'ge-terabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-terabank-usd-account', 'ge-terabank-usd-account', 'Terabank', 'both', 'GE', 'USD', 'terabank.ge', '/icons/banks/ge-terabank.png', '', 'enabled', 'bank', '#42614f', 'TE', false, NULL, 'Terabank', 'ge-terabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-terabank-eur-account', 'ge-terabank-eur-account', 'Terabank', 'both', 'GE', 'EUR', 'terabank.ge', '/icons/banks/ge-terabank.png', '', 'enabled', 'bank', '#42614f', 'TE', false, NULL, 'Terabank', 'ge-terabank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-silk', 'ge-silk', 'Silk Bank', 'both', 'GE', 'GEL', 'silkbank.ge', '/icons/banks/ge-silk.png', '', 'enabled', 'bank', '#42614f', 'SI', false, NULL, 'Silk Bank', 'ge-silk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-silk-usd-account', 'ge-silk-usd-account', 'Silk Bank', 'both', 'GE', 'USD', 'silkbank.ge', '/icons/banks/ge-silk.png', '', 'enabled', 'bank', '#42614f', 'SI', false, NULL, 'Silk Bank', 'ge-silk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-silk-eur-account', 'ge-silk-eur-account', 'Silk Bank', 'both', 'GE', 'EUR', 'silkbank.ge', '/icons/banks/ge-silk.png', '', 'enabled', 'bank', '#42614f', 'SI', false, NULL, 'Silk Bank', 'ge-silk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-procredit', 'ge-procredit', 'ProCredit Bank Georgia', 'both', 'GE', 'GEL', 'procreditbank.ge', '/icons/banks/ge-procredit.png', '', 'enabled', 'bank', '#42614f', 'PC', false, NULL, 'ProCredit Bank Georgia', 'ge-procredit', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-procredit-usd-account', 'ge-procredit-usd-account', 'ProCredit Bank Georgia', 'both', 'GE', 'USD', 'procreditbank.ge', '/icons/banks/ge-procredit.png', '', 'enabled', 'bank', '#42614f', 'PC', false, NULL, 'ProCredit Bank Georgia', 'ge-procredit', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-procredit-eur-account', 'ge-procredit-eur-account', 'ProCredit Bank Georgia', 'both', 'GE', 'EUR', 'procreditbank.ge', '/icons/banks/ge-procredit.png', '', 'enabled', 'bank', '#42614f', 'PC', false, NULL, 'ProCredit Bank Georgia', 'ge-procredit', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-cartu', 'ge-cartu', 'Cartu Bank', 'both', 'GE', 'GEL', 'cartubank.ge', '/icons/banks/ge-cartu.png', '', 'enabled', 'bank', '#42614f', 'CA', false, NULL, 'Cartu Bank', 'ge-cartu', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-cartu-usd-account', 'ge-cartu-usd-account', 'Cartu Bank', 'both', 'GE', 'USD', 'cartubank.ge', '/icons/banks/ge-cartu.png', '', 'enabled', 'bank', '#42614f', 'CA', false, NULL, 'Cartu Bank', 'ge-cartu', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-cartu-eur-account', 'ge-cartu-eur-account', 'Cartu Bank', 'both', 'GE', 'EUR', 'cartubank.ge', '/icons/banks/ge-cartu.png', '', 'enabled', 'bank', '#42614f', 'CA', false, NULL, 'Cartu Bank', 'ge-cartu', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-halyk', 'ge-halyk', 'Halyk Bank Georgia', 'both', 'GE', 'GEL', 'halykbank.ge', '/icons/banks/ge-halyk.png', '', 'enabled', 'bank', '#42614f', 'HA', false, NULL, 'Halyk Bank Georgia', 'ge-halyk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-halyk-usd-account', 'ge-halyk-usd-account', 'Halyk Bank Georgia', 'both', 'GE', 'USD', 'halykbank.ge', '/icons/banks/ge-halyk.png', '', 'enabled', 'bank', '#42614f', 'HA', false, NULL, 'Halyk Bank Georgia', 'ge-halyk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-halyk-eur-account', 'ge-halyk-eur-account', 'Halyk Bank Georgia', 'both', 'GE', 'EUR', 'halykbank.ge', '/icons/banks/ge-halyk.png', '', 'enabled', 'bank', '#42614f', 'HA', false, NULL, 'Halyk Bank Georgia', 'ge-halyk', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-pasha', 'ge-pasha', 'PASHA Bank Georgia', 'both', 'GE', 'GEL', 'pashabank.ge', '/icons/banks/ge-pasha.png', '', 'enabled', 'bank', '#42614f', 'PA', false, NULL, 'PASHA Bank Georgia', 'ge-pasha', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-pasha-usd-account', 'ge-pasha-usd-account', 'PASHA Bank Georgia', 'both', 'GE', 'USD', 'pashabank.ge', '/icons/banks/ge-pasha.png', '', 'enabled', 'bank', '#42614f', 'PA', false, NULL, 'PASHA Bank Georgia', 'ge-pasha', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-pasha-eur-account', 'ge-pasha-eur-account', 'PASHA Bank Georgia', 'both', 'GE', 'EUR', 'pashabank.ge', '/icons/banks/ge-pasha.png', '', 'enabled', 'bank', '#42614f', 'PA', false, NULL, 'PASHA Bank Georgia', 'ge-pasha', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-isbank', 'ge-isbank', 'Isbank Georgia', 'both', 'GE', 'GEL', 'isbank.ge', '/icons/banks/ge-isbank.png', '', 'enabled', 'bank', '#42614f', 'IS', false, NULL, 'Isbank Georgia', 'ge-isbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-isbank-usd-account', 'ge-isbank-usd-account', 'Isbank Georgia', 'both', 'GE', 'USD', 'isbank.ge', '/icons/banks/ge-isbank.png', '', 'enabled', 'bank', '#42614f', 'IS', false, NULL, 'Isbank Georgia', 'ge-isbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-isbank-eur-account', 'ge-isbank-eur-account', 'Isbank Georgia', 'both', 'GE', 'EUR', 'isbank.ge', '/icons/banks/ge-isbank.png', '', 'enabled', 'bank', '#42614f', 'IS', false, NULL, 'Isbank Georgia', 'ge-isbank', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-ziraat', 'ge-ziraat', 'Ziraat Bank Georgia', 'both', 'GE', 'GEL', 'ziraatbank.ge', '/icons/banks/ge-ziraat.png', '', 'enabled', 'bank', '#42614f', 'ZI', false, NULL, 'Ziraat Bank Georgia', 'ge-ziraat', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-ziraat-usd-account', 'ge-ziraat-usd-account', 'Ziraat Bank Georgia', 'both', 'GE', 'USD', 'ziraatbank.ge', '/icons/banks/ge-ziraat.png', '', 'enabled', 'bank', '#42614f', 'ZI', false, NULL, 'Ziraat Bank Georgia', 'ge-ziraat', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-ziraat-eur-account', 'ge-ziraat-eur-account', 'Ziraat Bank Georgia', 'both', 'GE', 'EUR', 'ziraatbank.ge', '/icons/banks/ge-ziraat.png', '', 'enabled', 'bank', '#42614f', 'ZI', false, NULL, 'Ziraat Bank Georgia', 'ge-ziraat', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-vtb', 'ge-vtb', 'VTB Bank Georgia', 'both', 'GE', 'GEL', 'vtb.ge', '/icons/banks/ge-vtb.svg', '', 'enabled', 'bank', '#42614f', 'VT', false, NULL, 'VTB Bank Georgia', 'ge-vtb', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-paysera', 'ge-paysera', 'Paysera Bank Georgia', 'both', 'GE', 'GEL', 'paysera.ge', '/icons/banks/ge-paysera.jpg', '', 'enabled', 'bank', '#42614f', 'PY', false, NULL, 'Paysera Bank Georgia', 'ge-paysera', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-paysera-usd-account', 'ge-paysera-usd-account', 'Paysera Bank Georgia', 'both', 'GE', 'USD', 'paysera.ge', '/icons/banks/ge-paysera.jpg', '', 'enabled', 'bank', '#42614f', 'PY', false, NULL, 'Paysera Bank Georgia', 'ge-paysera', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-paysera-eur-account', 'ge-paysera-eur-account', 'Paysera Bank Georgia', 'both', 'GE', 'EUR', 'paysera.ge', '/icons/banks/ge-paysera.jpg', '', 'enabled', 'bank', '#42614f', 'PY', false, NULL, 'Paysera Bank Georgia', 'ge-paysera', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-hash', 'ge-hash', 'Hash Bank', 'both', 'GE', 'GEL', 'hashbank.ge', '/icons/banks/ge-hash.png', '', 'enabled', 'bank', '#42614f', 'HB', false, NULL, 'Hash Bank', 'ge-hash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-hash-usd-account', 'ge-hash-usd-account', 'Hash Bank', 'both', 'GE', 'USD', 'hashbank.ge', '/icons/banks/ge-hash.png', '', 'enabled', 'bank', '#42614f', 'HB', false, NULL, 'Hash Bank', 'ge-hash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-hash-eur-account', 'ge-hash-eur-account', 'Hash Bank', 'both', 'GE', 'EUR', 'hashbank.ge', '/icons/banks/ge-hash.png', '', 'enabled', 'bank', '#42614f', 'HB', false, NULL, 'Hash Bank', 'ge-hash', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-pave', 'ge-pave', 'Pave Bank Georgia', 'both', 'GE', 'GEL', 'pavebank.com', '', '', 'enabled', 'bank', '#42614f', 'PV', false, NULL, 'Pave Bank Georgia', 'ge-pave', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-pave-usd-account', 'ge-pave-usd-account', 'Pave Bank Georgia', 'both', 'GE', 'USD', 'pavebank.com', '', '', 'enabled', 'bank', '#42614f', 'PV', false, NULL, 'Pave Bank Georgia', 'ge-pave', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-pave-eur-account', 'ge-pave-eur-account', 'Pave Bank Georgia', 'both', 'GE', 'EUR', 'pavebank.com', '', '', 'enabled', 'bank', '#42614f', 'PV', false, NULL, 'Pave Bank Georgia', 'ge-pave', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('ge-neo', 'ge-neo', 'Neo Georgian Bank', 'both', 'GE', 'GEL', '', '/icons/banks/ge-neo.jpg', '', 'enabled', 'bank', '#42614f', 'NE', false, NULL, 'Neo Georgian Bank', 'ge-neo', TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-usdt', 'global-usdt', 'Tether', 'both', 'GLOBAL', 'USDT', '', '/icons/assets/usdt.webp', '', 'enabled', 'wallet', '#26a17b', 'USDT', false, NULL, 'USDT', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-usdc', 'global-usdc', 'USD Coin', 'both', 'GLOBAL', 'USDC', '', '/icons/assets/usdc.webp', '', 'enabled', 'wallet', '#2775ca', 'USDC', false, NULL, 'USDC', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-btc', 'global-btc', 'Bitcoin', 'both', 'GLOBAL', 'BTC', '', '/icons/assets/btc.webp', '', 'enabled', 'wallet', '#f7931a', 'BTC', false, NULL, 'BTC', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-eth', 'global-eth', 'Ethereum', 'both', 'GLOBAL', 'ETH', '', '/icons/assets/eth.png', '', 'enabled', 'wallet', '#627eea', 'ETH', false, NULL, 'ETH', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-bnb', 'global-bnb', 'BNB', 'both', 'GLOBAL', 'BNB', '', '/icons/assets/bnb.png', '', 'enabled', 'wallet', '#f3ba2f', 'BNB', false, NULL, 'BNB', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-sol', 'global-sol', 'Solana', 'both', 'GLOBAL', 'SOL', '', '/icons/assets/sol.png', '', 'enabled', 'wallet', '#14f195', 'SOL', false, NULL, 'SOL', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-trx', 'global-trx', 'TRON', 'both', 'GLOBAL', 'TRX', '', '/icons/assets/trx.webp', '', 'enabled', 'wallet', '#ef0027', 'TRX', false, NULL, 'TRX', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-10set', 'global-10set', 'Tenset', 'both', 'GLOBAL', '10SET', '', '/icons/assets/10set.png', '', 'enabled', 'wallet', '#d5b169', '10SET', false, NULL, '10SET', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-acnon', 'global-acnon', 'Accenture (Ondo Tokenized Stock)', 'both', 'GLOBAL', 'ACNON', '', '/icons/assets/acnon.png', '', 'enabled', 'wallet', '#304ffe', 'ACNON', false, NULL, 'ACNON', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-ton', 'global-ton', 'Gram', 'both', 'GLOBAL', 'GRAM', '', '/icons/assets/gram.png', '', 'enabled', 'wallet', '#0098ea', 'GRAM', false, NULL, 'GRAM', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-aave', 'global-aave', 'Aave', 'both', 'GLOBAL', 'AAVE', '', '/icons/assets/aave.png', '', 'enabled', 'wallet', '#9391f7', 'AAVE', false, NULL, 'AAVE', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-aixbt', 'global-aixbt', 'aixbt', 'both', 'GLOBAL', 'AIXBT', '', '/icons/assets/aixbt.png', '', 'enabled', 'wallet', '#deef83', 'AIXBT', false, NULL, 'AIXBT', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-aevo', 'global-aevo', 'Aevo', 'both', 'GLOBAL', 'AEVO', '', '/icons/assets/aevo.png', '', 'enabled', 'wallet', '#a98fe9', 'AEVO', false, NULL, 'AEVO', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-ab', 'global-ab', 'AB', 'both', 'GLOBAL', 'AB', '', '/icons/assets/ab.png', '', 'enabled', 'wallet', '#237eb6', 'AB', false, NULL, 'AB', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-ever', 'global-ever', 'Everscale', 'both', 'GLOBAL', 'EVER', '', '/icons/assets/ever.svg', '', 'enabled', 'wallet', '#121739', 'EVER', false, NULL, 'EVER', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-doge', 'global-doge', 'Dogecoin', 'both', 'GLOBAL', 'DOGE', '', '/icons/assets/doge.webp', '', 'enabled', 'wallet', '#c2a633', 'DOGE', false, NULL, 'DOGE', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-ltc', 'global-ltc', 'Litecoin', 'both', 'GLOBAL', 'LTC', '', '/icons/assets/ltc.webp', '', 'enabled', 'wallet', '#345d9d', 'LTC', false, NULL, 'LTC', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-dai', 'global-dai', 'Dai', 'both', 'GLOBAL', 'DAI', '', '/icons/assets/dai.webp', '', 'enabled', 'wallet', '#f5ac37', 'DAI', false, NULL, 'DAI', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-fdusd', 'global-fdusd', 'First Digital USD', 'both', 'GLOBAL', 'FDUSD', '', '/icons/assets/fdusd.webp', '', 'enabled', 'wallet', '#1d1d1d', 'FD', false, NULL, 'FDUSD', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-xrp', 'global-xrp', 'XRP', 'both', 'GLOBAL', 'XRP', '', '/icons/assets/xrp.webp', '', 'enabled', 'wallet', '#23292f', 'XRP', false, NULL, 'XRP', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-ada', 'global-ada', 'Cardano', 'both', 'GLOBAL', 'ADA', '', '/icons/assets/ada.webp', '', 'enabled', 'wallet', '#0033ad', 'ADA', false, NULL, 'ADA', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-dot', 'global-dot', 'Polkadot', 'both', 'GLOBAL', 'DOT', '', '/icons/assets/dot.webp', '', 'enabled', 'wallet', '#e6007a', 'DOT', false, NULL, 'DOT', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-link', 'global-link', 'Chainlink', 'both', 'GLOBAL', 'LINK', '', '/icons/assets/link.webp', '', 'enabled', 'wallet', '#2a5ada', 'LINK', false, NULL, 'LINK', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-avax', 'global-avax', 'Avalanche', 'both', 'GLOBAL', 'AVAX', '', '/icons/assets/avax.png', '', 'enabled', 'wallet', '#e84142', 'AVAX', false, NULL, 'AVAX', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-matic', 'global-matic', 'Polygon', 'both', 'GLOBAL', 'MATIC', '', '/icons/assets/matic.webp', '', 'enabled', 'wallet', '#8247e5', 'MATIC', false, NULL, 'MATIC', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-bch', 'global-bch', 'Bitcoin Cash', 'both', 'GLOBAL', 'BCH', '', '/icons/assets/bch.webp', '', 'enabled', 'wallet', '#8dc351', 'BCH', false, NULL, 'BCH', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-near', 'global-near', 'NEAR Protocol', 'both', 'GLOBAL', 'NEAR', '', '/icons/assets/near.png', '', 'enabled', 'wallet', '#111827', 'NEAR', false, NULL, 'NEAR', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-apt', 'global-apt', 'Aptos', 'both', 'GLOBAL', 'APT', '', '/icons/assets/apt.png', '', 'enabled', 'wallet', '#111827', 'APT', false, NULL, 'APT', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-atom', 'global-atom', 'Cosmos', 'both', 'GLOBAL', 'ATOM', '', '/icons/assets/atom.webp', '', 'enabled', 'wallet', '#2e3148', 'ATOM', false, NULL, 'ATOM', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-uni', 'global-uni', 'Uniswap', 'both', 'GLOBAL', 'UNI', '', '/icons/assets/uni.webp', '', 'enabled', 'wallet', '#ff007a', 'UNI', false, NULL, 'UNI', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();

INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)
VALUES ('global-sui', 'global-sui', 'Sui', 'both', 'GLOBAL', 'SUI', '', '/icons/assets/sui.png', '', 'enabled', 'wallet', '#6fbcf0', 'SUI', false, NULL, 'SUI', NULL, TRUE, 'payment-methods/Providerfile')
ON CONFLICT (name) DO UPDATE SET
method_id = EXCLUDED.method_id,
display_name = EXCLUDED.display_name,
role = EXCLUDED.role,
country = EXCLUDED.country,
currency = EXCLUDED.currency,
domain = EXCLUDED.domain,
icon_url = EXCLUDED.icon_url,
status = EXCLUDED.status,
kind = EXCLUDED.kind,
color = EXCLUDED.color,
initials = EXCLUDED.initials,
popular = EXCLUDED.popular,
bank_fee_percent = EXCLUDED.bank_fee_percent,
p2p_query = EXCLUDED.p2p_query,
currency_group = EXCLUDED.currency_group,
picker_visible = TRUE,
source_file = EXCLUDED.source_file,
updated_at = now();