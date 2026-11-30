pub mod audio;
pub mod clock;
pub mod edit;
pub mod estimate;
pub mod gif_export;
pub mod inspect;
pub mod plan;
pub mod project;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    High,
    Medium,
    Low,
}
