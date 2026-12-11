-- Fail on historical cross-device collisions. Do not discard encrypted messages.
CREATE UNIQUE INDEX secret_messages_sender_client_id_idx
    ON secret_messages(sender_id, client_message_id);
ALTER TABLE secret_messages
    DROP CONSTRAINT IF EXISTS secret_messages_sender_device_id_client_message_id_key;
