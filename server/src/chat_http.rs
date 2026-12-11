use axum::{extract::State, http::HeaderMap, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{auth, error::{AppError, AppResult}, state::AppState};

#[derive(Deserialize)] pub struct SendMessage { #[serde(with="crate::wire_id")] pub conversation_id: i64, #[serde(with="crate::wire_id")] pub recipient_id: i64, pub client_message_id: Uuid, pub text: String }
#[derive(Deserialize)] pub struct MessageHistory { #[serde(with="crate::wire_id")] pub conversation_id: i64, pub before_message_id: Option<i64>, pub limit: Option<i64> }
#[derive(Serialize, FromRow)] pub struct ChatMessage { pub id:i64, #[serde(with="crate::wire_id")] pub conversation_id:i64, #[serde(with="crate::wire_id")] pub sender_id:i64, #[serde(with="crate::wire_id")] pub recipient_id:i64, pub client_message_id:Uuid, pub body:String, pub created_at:DateTime<Utc> }
#[derive(Serialize)] pub struct SendMessageResponse { pub message: ChatMessage, pub deduplicated: bool }

pub async fn allocate(State(state):State<AppState>, headers:HeaderMap)->AppResult<Json<serde_json::Value>>{
    auth::claims(&state,&headers)?;
    let id=state.message_ids.next_id().map_err(|e| AppError::Internal(e.into()))?;
    Ok(Json(serde_json::json!({"conversation_id": id.to_string()})))
}

pub async fn send(State(state):State<AppState>,headers:HeaderMap,Json(request):Json<SendMessage>)->AppResult<Json<SendMessageResponse>>{
    let claims=auth::claims(&state,&headers)?;let text=request.text.trim();
    let secret=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM secret_conversations WHERE conversation_id=$1)").bind(request.conversation_id).fetch_one(&state.db).await?;
    if secret{return Err(AppError::Conflict("Secret Chat requires the ciphertext endpoint"));}
    if text.is_empty()||text.len()>16_384{return Err(AppError::Invalid("message must contain 1..16384 characters"));}
    if request.recipient_id==claims.sub{return Err(AppError::Invalid("recipient must be another account"));}
    let exists=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM users WHERE id=$1 AND disabled_at IS NULL)").bind(request.recipient_id).fetch_one(&state.db).await?;
    if !exists{return Err(AppError::Invalid("recipient does not exist"));}
    let id=state.message_ids.next_id().map_err(|_|AppError::Invalid("message id generation failed"))?;
    let inserted=sqlx::query("INSERT INTO messages(id,conversation_id,sender_id,recipient_id,client_message_id,body,created_at) VALUES($1,$2,$3,$4,$5,$6,now()) ON CONFLICT(sender_id,client_message_id) DO NOTHING").bind(id).bind(request.conversation_id).bind(claims.sub).bind(request.recipient_id).bind(request.client_message_id).bind(text).execute(&state.db).await?.rows_affected()==1;
    let message=sqlx::query_as::<_,ChatMessage>("SELECT id,conversation_id,sender_id,recipient_id,client_message_id,body,created_at FROM messages WHERE sender_id=$1 AND client_message_id=$2").bind(claims.sub).bind(request.client_message_id).fetch_one(&state.db).await?;
    if !inserted && (message.conversation_id != request.conversation_id || message.recipient_id != request.recipient_id || message.body != text) {
        return Err(AppError::Conflict("client message id already used for a different send"));
    }
    Ok(Json(SendMessageResponse{message,deduplicated:!inserted}))
}

pub async fn history(State(state):State<AppState>,headers:HeaderMap,Json(request):Json<MessageHistory>)->AppResult<Json<Vec<ChatMessage>>>{
    let claims=auth::claims(&state,&headers)?;let limit=request.limit.unwrap_or(50).clamp(1,100);let before=request.before_message_id.unwrap_or(i64::MAX);
    let messages=sqlx::query_as::<_,ChatMessage>("SELECT id,conversation_id,sender_id,recipient_id,client_message_id,body,created_at FROM messages WHERE conversation_id=$1 AND id<$2 AND (sender_id=$3 OR recipient_id=$3) ORDER BY id DESC LIMIT $4").bind(request.conversation_id).bind(before).bind(claims.sub).bind(limit).fetch_all(&state.db).await?;
    Ok(Json(messages.into_iter().rev().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_payload_deserializes_all_required_identifiers() {
        let conversation_id = 9_007_199_254_740_993_i64;
        let recipient_id = 123_i64;
        let client_message_id = Uuid::new_v4();
        let payload = serde_json::json!({
            "conversation_id": conversation_id.to_string(), "recipient_id": recipient_id.to_string(),
            "client_message_id": client_message_id, "text": "hello"
        });
        let request: SendMessage = serde_json::from_value(payload).unwrap();
        assert_eq!(request.conversation_id, conversation_id);
        assert_eq!(request.recipient_id, recipient_id);
        assert_eq!(request.client_message_id, client_message_id);
        assert_eq!(request.text, "hello");
    }

    #[test]
    fn history_payload_supports_first_page_and_cursor_page() {
        let conversation_id = 9_007_199_254_740_993_i64;
        let first: MessageHistory = serde_json::from_value(serde_json::json!({"conversation_id": conversation_id.to_string()})).unwrap();
        assert!(first.before_message_id.is_none());
        assert!(first.limit.is_none());
        let cursor: MessageHistory = serde_json::from_value(serde_json::json!({"conversation_id": conversation_id.to_string(), "before_message_id": 42, "limit": 100})).unwrap();
        assert_eq!(cursor.before_message_id, Some(42));
        assert_eq!(cursor.limit, Some(100));
    }
}
