//! Laser: Ausschneiden und Gravieren mit einem Laser am GRBL-Board (z. B. K40 mit MKS DLC32).
//! Drei Bereiche wie beim Drehen und Fräsen: CAM, Simulation und Gerät.

pub mod aufnahme;
pub mod board;
pub mod geraet;
pub mod job;
pub mod kamera;
pub mod material;
pub mod projekt;
pub mod raster;
pub mod strich;
pub mod test;
pub mod zeit;
#[cfg(not(test))]
pub mod app;
#[cfg(not(test))]
mod geraet_ui;
#[cfg(not(test))]
mod kamera_ui;
#[cfg(not(test))]
mod sim_ui;
#[cfg(test)]
mod tests;
