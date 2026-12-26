"""The layout of a room as written down in `assets/rooms/<room>.toml`."""
import math
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from mathutils import Matrix, Vector


@dataclass
class Placed:
    """Something at a place in the room, turned around the vertical axis."""
    at: tuple[float, float, float]
    turn: float = 0
    tilt: float = 0
    scale: float = 1

    @property
    def matrix(self) -> Matrix:
        place = Matrix.Translation(Vector(self.at)) @ Matrix.Rotation(math.radians(self.turn), 4, 'Z')
        return place @ Matrix.Rotation(math.radians(self.tilt), 4, 'Y') @ Matrix.Scale(self.scale, 4)


@dataclass
class Piece(Placed):
    """A piece of the kit. `screens` names its monitors from left to right."""
    piece: str = ''
    screens: list[str] = field(default_factory=list)


@dataclass
class Screen(Placed):
    """A display that is not from the kit; `size` is that of its picture. It looks along -x like the walls of the kit."""
    name: str = ''
    size: tuple[float, float] = (1.6, 0.9)


@dataclass
class Lamp:
    """A lit rectangle that shines towards a point; `size` is its width and height as seen from there."""
    at: tuple[float, float, float]
    to: tuple[float, float, float]
    size: tuple[float, float]
    color: tuple[float, float, float] = (1, 1, 1)
    watts: float = 100


@dataclass
class Camera:
    """A view from one point to another. `width` is the horizontal angle in degrees."""
    name: str
    at: tuple[float, float, float]
    to: tuple[float, float, float]
    height: float


@dataclass
class Spot:
    """A place where Riggy can float, and what it looks at from there."""
    name: str
    at: tuple[float, float, float]
    to: tuple[float, float, float]


@dataclass
class Layout:
    # The names of the monitors for agents in the order in which Riggy uses them.
    monitors: list[str]
    # The name of the monitor for the settings.
    settings: str
    # The colour of the even light around Riggy.
    ambient: tuple[float, float, float]
    # How strong all light on Riggy is, compared with a dark desktop.
    riggy_light: float
    # How much of the light of the room reaches Riggy.
    room_light: float
    pieces: list[Piece]
    screens: list[Screen]
    lamps: list[Lamp]
    cameras: list[Camera]
    spots: list[Spot]


def read_layout(path: Path) -> Layout:
    text = tomllib.loads(path.read_text(encoding='utf8'))
    kinds = {'pieces': Piece, 'screens': Screen, 'lamps': Lamp, 'cameras': Camera, 'spots': Spot}
    return Layout(monitors=text['monitors'], settings=text['settings'], ambient=text['ambient'], riggy_light=text['riggy_light'], room_light=text['room_light'], **{key: [kind(**entry) for entry in text.get(key, [])] for key, kind in kinds.items()})
