-- Aggregate crawler observations contain no content addresses.
UPDATE audit_log SET scope_key=''
WHERE scope_key='*' AND resource_type='crawler'
  AND action='crawler.observation' AND resource_id IS NULL;
