//! Four-wheel vehicle motion on terrain for games, servers and previews.
mod preview;
mod road_motion;
mod vehicle;
pub use preview::{DriveInput, Pedals};
pub use road_motion::{RoadCar, RoadVehicle, VehicleLoadPoint};
pub use vehicle::{configured_car, number, positive, setting};
