-- Nearest-rank percentiles within each round. Keep all paired rounds so a
-- slow run cannot disappear into a pooled average.
WITH ranked AS (
    SELECT *, row_number() OVER w AS position,
           count(*) OVER (PARTITION BY name, codec, round) AS n
    FROM samples
    WINDOW w AS (PARTITION BY name, codec, round ORDER BY ready, request)
)
SELECT name, codec, round, count(*) AS requests,
       sum(skipped) AS skipped, round(avg(bytes), 1) AS bytes_per_poll,
       round(max(ready) FILTER (WHERE position = (n + 1) / 2), 4) AS p50_ready_ms,
       round(max(ready) FILTER (WHERE position = (95 * n + 99) / 100), 4) AS p95_ready_ms,
       round(avg(encode), 4) AS mean_encode_ms,
       round(avg(bridge), 4) AS mean_invoke_ms,
       round(avg(unpack), 4) AS mean_extra_decode_ms,
       round(avg(render), 4) AS mean_render_ms,
       round(100.0 * max(cpu) / max(elapsed), 3) AS host_core_pct
FROM ranked
GROUP BY name, codec, round
ORDER BY name, round, codec;
