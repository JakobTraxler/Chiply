//! Fräsen (früher FräsCAM): 2,5D-CAM für CNC-Fräsen
#[cfg(not(test))]
pub mod app;
#[cfg(not(test))]
pub mod teil3d;
pub mod anordnen;
pub mod auto;
pub mod cam;
pub mod dxf;
pub mod dock;
pub mod estlcam;
pub mod flach;
pub mod gcode;
pub mod geom;
pub mod laufweg;
pub mod model;
pub mod platte;
#[cfg(not(test))]
pub mod netz;
pub mod raeumen;
pub mod relief;
pub mod material;
pub mod schrift;
pub mod sender;
pub mod gewicht;
pub mod stand;
pub mod bild;
#[cfg(not(test))]
pub mod bildfenster;
pub mod umzeichnen;
pub mod svg;
pub mod thread;
pub mod vcarve;
#[cfg(test)]
mod tests;
pub mod bahn;
