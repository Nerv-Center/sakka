-- Submit-time capability refs: the source read-cap URL and the JSON array of
-- {format,url} write-cap outputs, minted by Sakka (the cap authority) at submit
-- and relayed to the worker by next_job. Nullable: legacy rows (minted at claim)
-- have NULL and next_job falls back to claim-time minting for them.
ALTER TABLE baitai_jobs ADD COLUMN download_url TEXT;
ALTER TABLE baitai_jobs ADD COLUMN outputs_json TEXT;
