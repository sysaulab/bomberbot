#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PowerupKind {
    BombUp,
    FireUp,
    LifeUp,
    Detonator,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Solid,
    Brick,
    Door,
    Powerup(PowerupKind),
}
