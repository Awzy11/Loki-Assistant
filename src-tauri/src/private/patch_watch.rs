//! Public build: Patch Watch actions are part of the private home-lab layer.
pub fn routes() -> axum::Router<std::sync::Arc<crate::core::Core>> {
    axum::Router::new()
}
