#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) enum AuthMode {
    #[default]
    Password,
    Cookies,
    Browser,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Phase {
    Login,
    Heroes,
    Playing,
    Results,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) enum RunEnd {
    #[default]
    Interrupted,
    Death,
    Surrender,
}
#[derive(Default)]
pub(in crate::app) struct Summary {
    pub(in crate::app) level: i32,
    pub(in crate::app) rescues: i32,
    pub(in crate::app) area: i32,
    pub(in crate::app) region: String,
    pub(in crate::app) survival: i32,
    pub(in crate::app) active: i32,
    pub(in crate::app) end: RunEnd,
}
#[cfg(test)]
pub(in crate::app) use crate::game::session::Handshake;
