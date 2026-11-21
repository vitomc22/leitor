//! Tradução EN→PT: motor Bergamot (via shim C) e fila de trabalho retomável.

pub mod queue;
#[cfg(feature = "bergamot")]
pub mod bergamot;

use anyhow::Result;

/// Qualquer motor de tradução (Bergamot no app; mocks nos testes).
pub trait Translator: Send + Sync {
    fn translate(&self, src: &[String]) -> Result<Vec<String>>;
}
