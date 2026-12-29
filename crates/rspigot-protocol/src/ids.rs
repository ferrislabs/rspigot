#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    V26_1,
    V26_2,
    V26_3,
    V26_4,
    V26_4_1,
}

impl Protocol {
    pub const ALL: &'static [Protocol] = &[
        Protocol::V26_1,
        Protocol::V26_2,
        Protocol::V26_3,
        Protocol::V26_4,
        Protocol::V26_4_1,
    ];

    pub const fn number(self) -> i32 {
        match self {
            Protocol::V26_1 => 775,
            Protocol::V26_2 => 776,
            Protocol::V26_3 => 777,
            Protocol::V26_4 => 778,
            Protocol::V26_4_1 => 779,
        }
    }

    pub fn from_number(number: i32) -> Option<Protocol> {
        match number {
            775 => Some(Protocol::V26_1),
            776 => Some(Protocol::V26_2),
            777 => Some(Protocol::V26_3),
            778 => Some(Protocol::V26_4),
            779 => Some(Protocol::V26_4_1),
            _ => None,
        }
    }

    pub const fn game_versions(self) -> &'static [&'static str] {
        match self {
            Protocol::V26_1 => &["26.1", "26.1.1", "26.1.2"],
            Protocol::V26_2 => &["26.2"],
            Protocol::V26_3 => &["26.3"],
            Protocol::V26_4 => &["26.4"],
            Protocol::V26_4_1 => &["26.4.1"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Handshake,
    Status,
    Login,
    Configuration,
    Play,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Clientbound,
    Serverbound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PacketKind(u16);

impl PacketKind {
    pub const fn id(self, protocol: Protocol) -> Option<i32> {
        KINDS[self.0 as usize].ids[protocol as usize]
    }

    pub fn from_id(
        protocol: Protocol,
        state: State,
        direction: Direction,
        id: i32,
    ) -> Option<PacketKind> {
        let table: &[PacketKind] = match (protocol, state, direction) {
            (Protocol::V26_1, State::Handshake, Direction::Serverbound) => &[PacketKind(0)],
            (Protocol::V26_2, State::Handshake, Direction::Serverbound) => &[PacketKind(0)],
            (Protocol::V26_3, State::Handshake, Direction::Serverbound) => &[PacketKind(0)],
            (Protocol::V26_4, State::Handshake, Direction::Serverbound) => &[PacketKind(0)],
            (Protocol::V26_4_1, State::Handshake, Direction::Serverbound) => &[PacketKind(0)],
            (Protocol::V26_1, State::Status, Direction::Clientbound) => {
                &[PacketKind(1), PacketKind(2)]
            }
            (Protocol::V26_2, State::Status, Direction::Clientbound) => {
                &[PacketKind(1), PacketKind(2)]
            }
            (Protocol::V26_3, State::Status, Direction::Clientbound) => {
                &[PacketKind(1), PacketKind(2)]
            }
            (Protocol::V26_4, State::Status, Direction::Clientbound) => {
                &[PacketKind(1), PacketKind(2)]
            }
            (Protocol::V26_4_1, State::Status, Direction::Clientbound) => {
                &[PacketKind(1), PacketKind(2)]
            }
            (Protocol::V26_1, State::Status, Direction::Serverbound) => {
                &[PacketKind(3), PacketKind(4)]
            }
            (Protocol::V26_2, State::Status, Direction::Serverbound) => {
                &[PacketKind(3), PacketKind(4)]
            }
            (Protocol::V26_3, State::Status, Direction::Serverbound) => {
                &[PacketKind(3), PacketKind(4)]
            }
            (Protocol::V26_4, State::Status, Direction::Serverbound) => {
                &[PacketKind(3), PacketKind(4)]
            }
            (Protocol::V26_4_1, State::Status, Direction::Serverbound) => {
                &[PacketKind(3), PacketKind(4)]
            }
            (Protocol::V26_1, State::Login, Direction::Clientbound) => &[
                PacketKind(5),
                PacketKind(6),
                PacketKind(7),
                PacketKind(8),
                PacketKind(9),
                PacketKind(10),
            ],
            (Protocol::V26_2, State::Login, Direction::Clientbound) => &[
                PacketKind(5),
                PacketKind(6),
                PacketKind(7),
                PacketKind(8),
                PacketKind(9),
                PacketKind(10),
            ],
            (Protocol::V26_3, State::Login, Direction::Clientbound) => &[
                PacketKind(5),
                PacketKind(6),
                PacketKind(7),
                PacketKind(8),
                PacketKind(9),
                PacketKind(10),
            ],
            (Protocol::V26_4, State::Login, Direction::Clientbound) => &[
                PacketKind(5),
                PacketKind(11),
                PacketKind(7),
                PacketKind(12),
                PacketKind(9),
                PacketKind(10),
                PacketKind(13),
            ],
            (Protocol::V26_4_1, State::Login, Direction::Clientbound) => &[
                PacketKind(5),
                PacketKind(11),
                PacketKind(7),
                PacketKind(12),
                PacketKind(9),
                PacketKind(10),
                PacketKind(13),
            ],
            (Protocol::V26_1, State::Login, Direction::Serverbound) => &[
                PacketKind(14),
                PacketKind(15),
                PacketKind(16),
                PacketKind(17),
                PacketKind(18),
            ],
            (Protocol::V26_2, State::Login, Direction::Serverbound) => &[
                PacketKind(14),
                PacketKind(15),
                PacketKind(16),
                PacketKind(17),
                PacketKind(18),
            ],
            (Protocol::V26_3, State::Login, Direction::Serverbound) => &[
                PacketKind(14),
                PacketKind(15),
                PacketKind(16),
                PacketKind(17),
                PacketKind(18),
            ],
            (Protocol::V26_4, State::Login, Direction::Serverbound) => &[
                PacketKind(14),
                PacketKind(15),
                PacketKind(16),
                PacketKind(17),
                PacketKind(18),
                PacketKind(19),
            ],
            (Protocol::V26_4_1, State::Login, Direction::Serverbound) => &[
                PacketKind(14),
                PacketKind(15),
                PacketKind(16),
                PacketKind(17),
                PacketKind(18),
                PacketKind(19),
            ],
            (Protocol::V26_1, State::Configuration, Direction::Clientbound) => &[
                PacketKind(20),
                PacketKind(21),
                PacketKind(22),
                PacketKind(23),
                PacketKind(24),
                PacketKind(25),
                PacketKind(26),
                PacketKind(27),
                PacketKind(28),
                PacketKind(29),
                PacketKind(30),
                PacketKind(31),
                PacketKind(32),
                PacketKind(33),
                PacketKind(34),
                PacketKind(35),
                PacketKind(36),
                PacketKind(37),
                PacketKind(38),
                PacketKind(39),
            ],
            (Protocol::V26_2, State::Configuration, Direction::Clientbound) => &[
                PacketKind(20),
                PacketKind(21),
                PacketKind(22),
                PacketKind(23),
                PacketKind(24),
                PacketKind(25),
                PacketKind(26),
                PacketKind(27),
                PacketKind(28),
                PacketKind(29),
                PacketKind(30),
                PacketKind(31),
                PacketKind(32),
                PacketKind(33),
                PacketKind(34),
                PacketKind(35),
                PacketKind(36),
                PacketKind(37),
                PacketKind(38),
                PacketKind(39),
            ],
            (Protocol::V26_3, State::Configuration, Direction::Clientbound) => &[
                PacketKind(20),
                PacketKind(21),
                PacketKind(22),
                PacketKind(23),
                PacketKind(24),
                PacketKind(25),
                PacketKind(26),
                PacketKind(27),
                PacketKind(28),
                PacketKind(29),
                PacketKind(40),
                PacketKind(30),
                PacketKind(31),
                PacketKind(32),
                PacketKind(33),
                PacketKind(34),
                PacketKind(35),
                PacketKind(36),
                PacketKind(37),
                PacketKind(38),
                PacketKind(39),
            ],
            (Protocol::V26_4, State::Configuration, Direction::Clientbound) => &[
                PacketKind(20),
                PacketKind(21),
                PacketKind(22),
                PacketKind(23),
                PacketKind(24),
                PacketKind(25),
                PacketKind(26),
                PacketKind(27),
                PacketKind(28),
                PacketKind(29),
                PacketKind(40),
                PacketKind(30),
                PacketKind(31),
                PacketKind(32),
                PacketKind(33),
                PacketKind(34),
                PacketKind(35),
                PacketKind(36),
                PacketKind(37),
                PacketKind(38),
                PacketKind(39),
                PacketKind(41),
            ],
            (Protocol::V26_4_1, State::Configuration, Direction::Clientbound) => &[
                PacketKind(20),
                PacketKind(21),
                PacketKind(22),
                PacketKind(23),
                PacketKind(24),
                PacketKind(25),
                PacketKind(26),
                PacketKind(27),
                PacketKind(28),
                PacketKind(29),
                PacketKind(40),
                PacketKind(30),
                PacketKind(31),
                PacketKind(32),
                PacketKind(33),
                PacketKind(34),
                PacketKind(35),
                PacketKind(36),
                PacketKind(37),
                PacketKind(38),
                PacketKind(39),
                PacketKind(41),
            ],
            (Protocol::V26_1, State::Configuration, Direction::Serverbound) => &[
                PacketKind(42),
                PacketKind(43),
                PacketKind(44),
                PacketKind(45),
                PacketKind(46),
                PacketKind(47),
                PacketKind(48),
                PacketKind(49),
                PacketKind(50),
                PacketKind(51),
            ],
            (Protocol::V26_2, State::Configuration, Direction::Serverbound) => &[
                PacketKind(42),
                PacketKind(43),
                PacketKind(44),
                PacketKind(45),
                PacketKind(46),
                PacketKind(47),
                PacketKind(48),
                PacketKind(49),
                PacketKind(50),
                PacketKind(51),
            ],
            (Protocol::V26_3, State::Configuration, Direction::Serverbound) => &[
                PacketKind(42),
                PacketKind(43),
                PacketKind(44),
                PacketKind(45),
                PacketKind(46),
                PacketKind(47),
                PacketKind(48),
                PacketKind(49),
                PacketKind(50),
                PacketKind(51),
            ],
            (Protocol::V26_4, State::Configuration, Direction::Serverbound) => &[
                PacketKind(42),
                PacketKind(43),
                PacketKind(44),
                PacketKind(45),
                PacketKind(46),
                PacketKind(47),
                PacketKind(48),
                PacketKind(49),
                PacketKind(50),
                PacketKind(51),
            ],
            (Protocol::V26_4_1, State::Configuration, Direction::Serverbound) => &[
                PacketKind(42),
                PacketKind(43),
                PacketKind(44),
                PacketKind(45),
                PacketKind(46),
                PacketKind(47),
                PacketKind(48),
                PacketKind(49),
                PacketKind(50),
                PacketKind(51),
            ],
            (Protocol::V26_1, State::Play, Direction::Clientbound) => &[
                PacketKind(52),
                PacketKind(53),
                PacketKind(54),
                PacketKind(55),
                PacketKind(56),
                PacketKind(57),
                PacketKind(58),
                PacketKind(59),
                PacketKind(60),
                PacketKind(61),
                PacketKind(62),
                PacketKind(63),
                PacketKind(64),
                PacketKind(65),
                PacketKind(66),
                PacketKind(67),
                PacketKind(68),
                PacketKind(69),
                PacketKind(70),
                PacketKind(71),
                PacketKind(72),
                PacketKind(73),
                PacketKind(74),
                PacketKind(75),
                PacketKind(76),
                PacketKind(77),
                PacketKind(78),
                PacketKind(79),
                PacketKind(80),
                PacketKind(81),
                PacketKind(82),
                PacketKind(83),
                PacketKind(84),
                PacketKind(85),
                PacketKind(86),
                PacketKind(87),
                PacketKind(88),
                PacketKind(89),
                PacketKind(90),
                PacketKind(91),
                PacketKind(92),
                PacketKind(93),
                PacketKind(94),
                PacketKind(95),
                PacketKind(96),
                PacketKind(97),
                PacketKind(98),
                PacketKind(99),
                PacketKind(100),
                PacketKind(101),
                PacketKind(102),
                PacketKind(103),
                PacketKind(104),
                PacketKind(105),
                PacketKind(106),
                PacketKind(107),
                PacketKind(108),
                PacketKind(109),
                PacketKind(110),
                PacketKind(111),
                PacketKind(112),
                PacketKind(113),
                PacketKind(114),
                PacketKind(115),
                PacketKind(116),
                PacketKind(117),
                PacketKind(118),
                PacketKind(119),
                PacketKind(120),
                PacketKind(121),
                PacketKind(122),
                PacketKind(123),
                PacketKind(124),
                PacketKind(125),
                PacketKind(126),
                PacketKind(127),
                PacketKind(128),
                PacketKind(129),
                PacketKind(130),
                PacketKind(131),
                PacketKind(132),
                PacketKind(133),
                PacketKind(134),
                PacketKind(135),
                PacketKind(136),
                PacketKind(137),
                PacketKind(138),
                PacketKind(139),
                PacketKind(140),
                PacketKind(141),
                PacketKind(142),
                PacketKind(143),
                PacketKind(144),
                PacketKind(145),
                PacketKind(146),
                PacketKind(147),
                PacketKind(148),
                PacketKind(149),
                PacketKind(150),
                PacketKind(151),
                PacketKind(152),
                PacketKind(153),
                PacketKind(154),
                PacketKind(155),
                PacketKind(156),
                PacketKind(157),
                PacketKind(158),
                PacketKind(159),
                PacketKind(160),
                PacketKind(161),
                PacketKind(162),
                PacketKind(163),
                PacketKind(164),
                PacketKind(165),
                PacketKind(166),
                PacketKind(167),
                PacketKind(168),
                PacketKind(169),
                PacketKind(170),
                PacketKind(171),
                PacketKind(172),
                PacketKind(173),
                PacketKind(174),
                PacketKind(175),
                PacketKind(176),
                PacketKind(177),
                PacketKind(178),
                PacketKind(179),
                PacketKind(180),
                PacketKind(181),
                PacketKind(182),
                PacketKind(183),
                PacketKind(184),
                PacketKind(185),
                PacketKind(186),
                PacketKind(187),
                PacketKind(188),
                PacketKind(189),
                PacketKind(190),
                PacketKind(191),
                PacketKind(192),
            ],
            (Protocol::V26_2, State::Play, Direction::Clientbound) => &[
                PacketKind(52),
                PacketKind(53),
                PacketKind(54),
                PacketKind(55),
                PacketKind(56),
                PacketKind(57),
                PacketKind(58),
                PacketKind(59),
                PacketKind(60),
                PacketKind(61),
                PacketKind(62),
                PacketKind(63),
                PacketKind(64),
                PacketKind(65),
                PacketKind(66),
                PacketKind(67),
                PacketKind(68),
                PacketKind(69),
                PacketKind(70),
                PacketKind(71),
                PacketKind(72),
                PacketKind(73),
                PacketKind(74),
                PacketKind(75),
                PacketKind(76),
                PacketKind(77),
                PacketKind(78),
                PacketKind(79),
                PacketKind(80),
                PacketKind(81),
                PacketKind(82),
                PacketKind(83),
                PacketKind(84),
                PacketKind(85),
                PacketKind(86),
                PacketKind(87),
                PacketKind(88),
                PacketKind(89),
                PacketKind(90),
                PacketKind(91),
                PacketKind(92),
                PacketKind(93),
                PacketKind(94),
                PacketKind(95),
                PacketKind(96),
                PacketKind(97),
                PacketKind(98),
                PacketKind(99),
                PacketKind(100),
                PacketKind(101),
                PacketKind(102),
                PacketKind(103),
                PacketKind(104),
                PacketKind(105),
                PacketKind(106),
                PacketKind(107),
                PacketKind(108),
                PacketKind(109),
                PacketKind(110),
                PacketKind(111),
                PacketKind(112),
                PacketKind(113),
                PacketKind(114),
                PacketKind(115),
                PacketKind(116),
                PacketKind(117),
                PacketKind(118),
                PacketKind(119),
                PacketKind(120),
                PacketKind(121),
                PacketKind(122),
                PacketKind(123),
                PacketKind(124),
                PacketKind(125),
                PacketKind(126),
                PacketKind(127),
                PacketKind(128),
                PacketKind(129),
                PacketKind(130),
                PacketKind(131),
                PacketKind(132),
                PacketKind(133),
                PacketKind(134),
                PacketKind(135),
                PacketKind(136),
                PacketKind(137),
                PacketKind(138),
                PacketKind(139),
                PacketKind(140),
                PacketKind(141),
                PacketKind(142),
                PacketKind(143),
                PacketKind(144),
                PacketKind(145),
                PacketKind(146),
                PacketKind(147),
                PacketKind(148),
                PacketKind(149),
                PacketKind(150),
                PacketKind(151),
                PacketKind(152),
                PacketKind(153),
                PacketKind(154),
                PacketKind(155),
                PacketKind(156),
                PacketKind(157),
                PacketKind(158),
                PacketKind(159),
                PacketKind(160),
                PacketKind(161),
                PacketKind(162),
                PacketKind(163),
                PacketKind(164),
                PacketKind(165),
                PacketKind(166),
                PacketKind(167),
                PacketKind(168),
                PacketKind(169),
                PacketKind(170),
                PacketKind(171),
                PacketKind(172),
                PacketKind(173),
                PacketKind(174),
                PacketKind(175),
                PacketKind(176),
                PacketKind(177),
                PacketKind(178),
                PacketKind(179),
                PacketKind(180),
                PacketKind(181),
                PacketKind(182),
                PacketKind(183),
                PacketKind(184),
                PacketKind(185),
                PacketKind(186),
                PacketKind(187),
                PacketKind(188),
                PacketKind(189),
                PacketKind(190),
                PacketKind(191),
                PacketKind(192),
            ],
            (Protocol::V26_3, State::Play, Direction::Clientbound) => &[
                PacketKind(52),
                PacketKind(53),
                PacketKind(54),
                PacketKind(55),
                PacketKind(56),
                PacketKind(57),
                PacketKind(58),
                PacketKind(59),
                PacketKind(60),
                PacketKind(61),
                PacketKind(62),
                PacketKind(63),
                PacketKind(64),
                PacketKind(65),
                PacketKind(66),
                PacketKind(67),
                PacketKind(68),
                PacketKind(69),
                PacketKind(70),
                PacketKind(71),
                PacketKind(72),
                PacketKind(73),
                PacketKind(74),
                PacketKind(75),
                PacketKind(76),
                PacketKind(77),
                PacketKind(78),
                PacketKind(79),
                PacketKind(80),
                PacketKind(81),
                PacketKind(82),
                PacketKind(83),
                PacketKind(84),
                PacketKind(85),
                PacketKind(86),
                PacketKind(87),
                PacketKind(88),
                PacketKind(193),
                PacketKind(89),
                PacketKind(90),
                PacketKind(91),
                PacketKind(92),
                PacketKind(93),
                PacketKind(94),
                PacketKind(95),
                PacketKind(96),
                PacketKind(97),
                PacketKind(98),
                PacketKind(99),
                PacketKind(100),
                PacketKind(101),
                PacketKind(102),
                PacketKind(103),
                PacketKind(104),
                PacketKind(105),
                PacketKind(106),
                PacketKind(107),
                PacketKind(108),
                PacketKind(109),
                PacketKind(110),
                PacketKind(111),
                PacketKind(112),
                PacketKind(113),
                PacketKind(114),
                PacketKind(115),
                PacketKind(116),
                PacketKind(117),
                PacketKind(118),
                PacketKind(119),
                PacketKind(120),
                PacketKind(121),
                PacketKind(122),
                PacketKind(123),
                PacketKind(124),
                PacketKind(125),
                PacketKind(126),
                PacketKind(127),
                PacketKind(128),
                PacketKind(129),
                PacketKind(130),
                PacketKind(131),
                PacketKind(132),
                PacketKind(133),
                PacketKind(194),
                PacketKind(134),
                PacketKind(135),
                PacketKind(136),
                PacketKind(137),
                PacketKind(138),
                PacketKind(139),
                PacketKind(140),
                PacketKind(141),
                PacketKind(142),
                PacketKind(143),
                PacketKind(144),
                PacketKind(145),
                PacketKind(146),
                PacketKind(147),
                PacketKind(148),
                PacketKind(149),
                PacketKind(150),
                PacketKind(151),
                PacketKind(152),
                PacketKind(153),
                PacketKind(154),
                PacketKind(155),
                PacketKind(156),
                PacketKind(157),
                PacketKind(158),
                PacketKind(159),
                PacketKind(160),
                PacketKind(161),
                PacketKind(162),
                PacketKind(163),
                PacketKind(164),
                PacketKind(165),
                PacketKind(166),
                PacketKind(167),
                PacketKind(168),
                PacketKind(169),
                PacketKind(170),
                PacketKind(171),
                PacketKind(172),
                PacketKind(195),
                PacketKind(173),
                PacketKind(174),
                PacketKind(175),
                PacketKind(176),
                PacketKind(177),
                PacketKind(178),
                PacketKind(179),
                PacketKind(180),
                PacketKind(181),
                PacketKind(182),
                PacketKind(183),
                PacketKind(184),
                PacketKind(185),
                PacketKind(186),
                PacketKind(187),
                PacketKind(188),
                PacketKind(189),
                PacketKind(190),
                PacketKind(191),
                PacketKind(192),
            ],
            (Protocol::V26_4, State::Play, Direction::Clientbound) => &[
                PacketKind(52),
                PacketKind(53),
                PacketKind(196),
                PacketKind(54),
                PacketKind(55),
                PacketKind(56),
                PacketKind(57),
                PacketKind(58),
                PacketKind(59),
                PacketKind(60),
                PacketKind(61),
                PacketKind(62),
                PacketKind(63),
                PacketKind(64),
                PacketKind(65),
                PacketKind(66),
                PacketKind(67),
                PacketKind(68),
                PacketKind(69),
                PacketKind(70),
                PacketKind(71),
                PacketKind(72),
                PacketKind(73),
                PacketKind(74),
                PacketKind(75),
                PacketKind(76),
                PacketKind(77),
                PacketKind(78),
                PacketKind(79),
                PacketKind(80),
                PacketKind(81),
                PacketKind(82),
                PacketKind(83),
                PacketKind(84),
                PacketKind(85),
                PacketKind(86),
                PacketKind(87),
                PacketKind(88),
                PacketKind(193),
                PacketKind(89),
                PacketKind(90),
                PacketKind(91),
                PacketKind(92),
                PacketKind(93),
                PacketKind(94),
                PacketKind(95),
                PacketKind(96),
                PacketKind(97),
                PacketKind(98),
                PacketKind(99),
                PacketKind(100),
                PacketKind(101),
                PacketKind(102),
                PacketKind(103),
                PacketKind(104),
                PacketKind(105),
                PacketKind(106),
                PacketKind(107),
                PacketKind(108),
                PacketKind(109),
                PacketKind(110),
                PacketKind(111),
                PacketKind(112),
                PacketKind(113),
                PacketKind(114),
                PacketKind(115),
                PacketKind(116),
                PacketKind(117),
                PacketKind(118),
                PacketKind(119),
                PacketKind(120),
                PacketKind(121),
                PacketKind(122),
                PacketKind(123),
                PacketKind(124),
                PacketKind(125),
                PacketKind(126),
                PacketKind(127),
                PacketKind(128),
                PacketKind(129),
                PacketKind(130),
                PacketKind(131),
                PacketKind(132),
                PacketKind(133),
                PacketKind(194),
                PacketKind(134),
                PacketKind(135),
                PacketKind(136),
                PacketKind(137),
                PacketKind(138),
                PacketKind(139),
                PacketKind(140),
                PacketKind(141),
                PacketKind(142),
                PacketKind(143),
                PacketKind(144),
                PacketKind(145),
                PacketKind(146),
                PacketKind(147),
                PacketKind(148),
                PacketKind(149),
                PacketKind(150),
                PacketKind(151),
                PacketKind(152),
                PacketKind(153),
                PacketKind(154),
                PacketKind(155),
                PacketKind(156),
                PacketKind(157),
                PacketKind(158),
                PacketKind(159),
                PacketKind(160),
                PacketKind(161),
                PacketKind(162),
                PacketKind(163),
                PacketKind(164),
                PacketKind(165),
                PacketKind(166),
                PacketKind(167),
                PacketKind(168),
                PacketKind(169),
                PacketKind(170),
                PacketKind(171),
                PacketKind(172),
                PacketKind(195),
                PacketKind(173),
                PacketKind(174),
                PacketKind(175),
                PacketKind(176),
                PacketKind(177),
                PacketKind(178),
                PacketKind(179),
                PacketKind(180),
                PacketKind(181),
                PacketKind(182),
                PacketKind(183),
                PacketKind(184),
                PacketKind(185),
                PacketKind(186),
                PacketKind(187),
                PacketKind(188),
                PacketKind(189),
                PacketKind(190),
                PacketKind(191),
                PacketKind(192),
            ],
            (Protocol::V26_4_1, State::Play, Direction::Clientbound) => &[
                PacketKind(52),
                PacketKind(53),
                PacketKind(196),
                PacketKind(54),
                PacketKind(55),
                PacketKind(56),
                PacketKind(57),
                PacketKind(58),
                PacketKind(59),
                PacketKind(60),
                PacketKind(61),
                PacketKind(62),
                PacketKind(63),
                PacketKind(64),
                PacketKind(65),
                PacketKind(66),
                PacketKind(67),
                PacketKind(68),
                PacketKind(69),
                PacketKind(70),
                PacketKind(71),
                PacketKind(72),
                PacketKind(73),
                PacketKind(74),
                PacketKind(75),
                PacketKind(76),
                PacketKind(77),
                PacketKind(78),
                PacketKind(79),
                PacketKind(80),
                PacketKind(81),
                PacketKind(82),
                PacketKind(83),
                PacketKind(84),
                PacketKind(85),
                PacketKind(86),
                PacketKind(87),
                PacketKind(88),
                PacketKind(193),
                PacketKind(89),
                PacketKind(90),
                PacketKind(91),
                PacketKind(92),
                PacketKind(93),
                PacketKind(94),
                PacketKind(95),
                PacketKind(96),
                PacketKind(97),
                PacketKind(98),
                PacketKind(99),
                PacketKind(100),
                PacketKind(101),
                PacketKind(102),
                PacketKind(103),
                PacketKind(104),
                PacketKind(105),
                PacketKind(106),
                PacketKind(107),
                PacketKind(108),
                PacketKind(109),
                PacketKind(110),
                PacketKind(111),
                PacketKind(112),
                PacketKind(113),
                PacketKind(114),
                PacketKind(115),
                PacketKind(116),
                PacketKind(117),
                PacketKind(118),
                PacketKind(119),
                PacketKind(120),
                PacketKind(121),
                PacketKind(122),
                PacketKind(123),
                PacketKind(124),
                PacketKind(125),
                PacketKind(126),
                PacketKind(127),
                PacketKind(128),
                PacketKind(129),
                PacketKind(130),
                PacketKind(131),
                PacketKind(132),
                PacketKind(133),
                PacketKind(194),
                PacketKind(134),
                PacketKind(135),
                PacketKind(136),
                PacketKind(137),
                PacketKind(138),
                PacketKind(139),
                PacketKind(140),
                PacketKind(141),
                PacketKind(142),
                PacketKind(143),
                PacketKind(144),
                PacketKind(145),
                PacketKind(146),
                PacketKind(147),
                PacketKind(148),
                PacketKind(149),
                PacketKind(150),
                PacketKind(151),
                PacketKind(152),
                PacketKind(153),
                PacketKind(154),
                PacketKind(155),
                PacketKind(156),
                PacketKind(157),
                PacketKind(158),
                PacketKind(159),
                PacketKind(160),
                PacketKind(161),
                PacketKind(162),
                PacketKind(163),
                PacketKind(164),
                PacketKind(165),
                PacketKind(166),
                PacketKind(167),
                PacketKind(168),
                PacketKind(169),
                PacketKind(170),
                PacketKind(171),
                PacketKind(172),
                PacketKind(195),
                PacketKind(173),
                PacketKind(174),
                PacketKind(175),
                PacketKind(176),
                PacketKind(177),
                PacketKind(178),
                PacketKind(179),
                PacketKind(180),
                PacketKind(181),
                PacketKind(182),
                PacketKind(183),
                PacketKind(184),
                PacketKind(185),
                PacketKind(186),
                PacketKind(187),
                PacketKind(188),
                PacketKind(189),
                PacketKind(190),
                PacketKind(191),
                PacketKind(192),
            ],
            (Protocol::V26_1, State::Play, Direction::Serverbound) => &[
                PacketKind(197),
                PacketKind(198),
                PacketKind(199),
                PacketKind(200),
                PacketKind(201),
                PacketKind(202),
                PacketKind(203),
                PacketKind(204),
                PacketKind(205),
                PacketKind(206),
                PacketKind(207),
                PacketKind(208),
                PacketKind(209),
                PacketKind(210),
                PacketKind(211),
                PacketKind(212),
                PacketKind(213),
                PacketKind(214),
                PacketKind(215),
                PacketKind(216),
                PacketKind(217),
                PacketKind(218),
                PacketKind(219),
                PacketKind(220),
                PacketKind(221),
                PacketKind(222),
                PacketKind(223),
                PacketKind(224),
                PacketKind(225),
                PacketKind(226),
                PacketKind(227),
                PacketKind(228),
                PacketKind(229),
                PacketKind(230),
                PacketKind(231),
                PacketKind(232),
                PacketKind(233),
                PacketKind(234),
                PacketKind(235),
                PacketKind(236),
                PacketKind(237),
                PacketKind(238),
                PacketKind(239),
                PacketKind(240),
                PacketKind(241),
                PacketKind(242),
                PacketKind(243),
                PacketKind(244),
                PacketKind(245),
                PacketKind(246),
                PacketKind(247),
                PacketKind(248),
                PacketKind(249),
                PacketKind(250),
                PacketKind(251),
                PacketKind(252),
                PacketKind(253),
                PacketKind(254),
                PacketKind(255),
                PacketKind(256),
                PacketKind(257),
                PacketKind(258),
                PacketKind(259),
                PacketKind(260),
                PacketKind(261),
                PacketKind(262),
                PacketKind(263),
                PacketKind(264),
                PacketKind(265),
            ],
            (Protocol::V26_2, State::Play, Direction::Serverbound) => &[
                PacketKind(197),
                PacketKind(198),
                PacketKind(199),
                PacketKind(200),
                PacketKind(201),
                PacketKind(202),
                PacketKind(203),
                PacketKind(204),
                PacketKind(205),
                PacketKind(206),
                PacketKind(207),
                PacketKind(208),
                PacketKind(209),
                PacketKind(210),
                PacketKind(211),
                PacketKind(212),
                PacketKind(213),
                PacketKind(214),
                PacketKind(215),
                PacketKind(216),
                PacketKind(217),
                PacketKind(218),
                PacketKind(219),
                PacketKind(220),
                PacketKind(221),
                PacketKind(222),
                PacketKind(223),
                PacketKind(224),
                PacketKind(225),
                PacketKind(226),
                PacketKind(227),
                PacketKind(228),
                PacketKind(229),
                PacketKind(230),
                PacketKind(231),
                PacketKind(232),
                PacketKind(233),
                PacketKind(234),
                PacketKind(235),
                PacketKind(236),
                PacketKind(237),
                PacketKind(238),
                PacketKind(239),
                PacketKind(240),
                PacketKind(241),
                PacketKind(242),
                PacketKind(243),
                PacketKind(244),
                PacketKind(245),
                PacketKind(246),
                PacketKind(247),
                PacketKind(248),
                PacketKind(249),
                PacketKind(250),
                PacketKind(251),
                PacketKind(252),
                PacketKind(253),
                PacketKind(254),
                PacketKind(255),
                PacketKind(256),
                PacketKind(257),
                PacketKind(258),
                PacketKind(266),
                PacketKind(260),
                PacketKind(261),
                PacketKind(262),
                PacketKind(263),
                PacketKind(264),
                PacketKind(265),
            ],
            (Protocol::V26_3, State::Play, Direction::Serverbound) => &[
                PacketKind(197),
                PacketKind(198),
                PacketKind(199),
                PacketKind(200),
                PacketKind(201),
                PacketKind(202),
                PacketKind(203),
                PacketKind(204),
                PacketKind(205),
                PacketKind(206),
                PacketKind(207),
                PacketKind(208),
                PacketKind(209),
                PacketKind(210),
                PacketKind(211),
                PacketKind(212),
                PacketKind(213),
                PacketKind(214),
                PacketKind(215),
                PacketKind(216),
                PacketKind(217),
                PacketKind(218),
                PacketKind(219),
                PacketKind(220),
                PacketKind(221),
                PacketKind(222),
                PacketKind(223),
                PacketKind(224),
                PacketKind(225),
                PacketKind(226),
                PacketKind(227),
                PacketKind(228),
                PacketKind(229),
                PacketKind(230),
                PacketKind(231),
                PacketKind(232),
                PacketKind(233),
                PacketKind(234),
                PacketKind(235),
                PacketKind(236),
                PacketKind(237),
                PacketKind(238),
                PacketKind(239),
                PacketKind(240),
                PacketKind(241),
                PacketKind(242),
                PacketKind(267),
                PacketKind(243),
                PacketKind(244),
                PacketKind(245),
                PacketKind(246),
                PacketKind(247),
                PacketKind(248),
                PacketKind(249),
                PacketKind(250),
                PacketKind(251),
                PacketKind(252),
                PacketKind(253),
                PacketKind(254),
                PacketKind(255),
                PacketKind(256),
                PacketKind(257),
                PacketKind(258),
                PacketKind(266),
                PacketKind(261),
                PacketKind(262),
                PacketKind(263),
                PacketKind(264),
                PacketKind(265),
            ],
            (Protocol::V26_4, State::Play, Direction::Serverbound) => &[
                PacketKind(197),
                PacketKind(198),
                PacketKind(199),
                PacketKind(200),
                PacketKind(201),
                PacketKind(202),
                PacketKind(203),
                PacketKind(204),
                PacketKind(205),
                PacketKind(206),
                PacketKind(207),
                PacketKind(208),
                PacketKind(209),
                PacketKind(210),
                PacketKind(211),
                PacketKind(212),
                PacketKind(213),
                PacketKind(214),
                PacketKind(215),
                PacketKind(216),
                PacketKind(217),
                PacketKind(218),
                PacketKind(219),
                PacketKind(220),
                PacketKind(221),
                PacketKind(222),
                PacketKind(223),
                PacketKind(224),
                PacketKind(225),
                PacketKind(226),
                PacketKind(227),
                PacketKind(228),
                PacketKind(229),
                PacketKind(230),
                PacketKind(231),
                PacketKind(232),
                PacketKind(233),
                PacketKind(234),
                PacketKind(235),
                PacketKind(236),
                PacketKind(237),
                PacketKind(238),
                PacketKind(239),
                PacketKind(240),
                PacketKind(241),
                PacketKind(242),
                PacketKind(267),
                PacketKind(243),
                PacketKind(244),
                PacketKind(245),
                PacketKind(246),
                PacketKind(247),
                PacketKind(248),
                PacketKind(249),
                PacketKind(250),
                PacketKind(251),
                PacketKind(252),
                PacketKind(253),
                PacketKind(254),
                PacketKind(255),
                PacketKind(256),
                PacketKind(257),
                PacketKind(258),
                PacketKind(266),
                PacketKind(261),
                PacketKind(262),
                PacketKind(263),
                PacketKind(264),
                PacketKind(265),
            ],
            (Protocol::V26_4_1, State::Play, Direction::Serverbound) => &[
                PacketKind(197),
                PacketKind(198),
                PacketKind(199),
                PacketKind(200),
                PacketKind(201),
                PacketKind(202),
                PacketKind(203),
                PacketKind(204),
                PacketKind(205),
                PacketKind(206),
                PacketKind(207),
                PacketKind(208),
                PacketKind(209),
                PacketKind(210),
                PacketKind(211),
                PacketKind(212),
                PacketKind(213),
                PacketKind(214),
                PacketKind(215),
                PacketKind(216),
                PacketKind(217),
                PacketKind(218),
                PacketKind(219),
                PacketKind(220),
                PacketKind(221),
                PacketKind(222),
                PacketKind(223),
                PacketKind(224),
                PacketKind(225),
                PacketKind(226),
                PacketKind(227),
                PacketKind(228),
                PacketKind(229),
                PacketKind(230),
                PacketKind(231),
                PacketKind(232),
                PacketKind(233),
                PacketKind(234),
                PacketKind(235),
                PacketKind(236),
                PacketKind(237),
                PacketKind(238),
                PacketKind(239),
                PacketKind(240),
                PacketKind(241),
                PacketKind(242),
                PacketKind(267),
                PacketKind(243),
                PacketKind(244),
                PacketKind(245),
                PacketKind(246),
                PacketKind(247),
                PacketKind(248),
                PacketKind(249),
                PacketKind(250),
                PacketKind(251),
                PacketKind(252),
                PacketKind(253),
                PacketKind(254),
                PacketKind(255),
                PacketKind(256),
                PacketKind(257),
                PacketKind(258),
                PacketKind(266),
                PacketKind(261),
                PacketKind(262),
                PacketKind(263),
                PacketKind(264),
                PacketKind(265),
            ],
            _ => &[],
        };
        usize::try_from(id)
            .ok()
            .and_then(|index| table.get(index).copied())
    }

    pub fn name(self) -> &'static str {
        KINDS[self.0 as usize].name
    }

    pub fn state(self) -> State {
        KINDS[self.0 as usize].state
    }

    pub fn direction(self) -> Direction {
        KINDS[self.0 as usize].direction
    }
}

struct KindInfo {
    name: &'static str,
    state: State,
    direction: Direction,
    ids: [Option<i32>; 5],
}

static KINDS: [KindInfo; 268] = [
    KindInfo {
        name: "minecraft:intention",
        state: State::Handshake,
        direction: Direction::Serverbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:status_response",
        state: State::Status,
        direction: Direction::Clientbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:pong_response",
        state: State::Status,
        direction: Direction::Clientbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:status_request",
        state: State::Status,
        direction: Direction::Serverbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:ping_request",
        state: State::Status,
        direction: Direction::Serverbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:login_disconnect",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:hello",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [Some(1), Some(1), Some(1), None, None],
    },
    KindInfo {
        name: "minecraft:login_finished",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [Some(2), Some(2), Some(2), Some(2), Some(2)],
    },
    KindInfo {
        name: "minecraft:login_compression",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [Some(3), Some(3), Some(3), None, None],
    },
    KindInfo {
        name: "minecraft:custom_query",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [Some(4), Some(4), Some(4), Some(4), Some(4)],
    },
    KindInfo {
        name: "minecraft:cookie_request",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [Some(5), Some(5), Some(5), Some(5), Some(5)],
    },
    KindInfo {
        name: "minecraft:key",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [None, None, None, Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:setup_compression",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [None, None, None, Some(3), Some(3)],
    },
    KindInfo {
        name: "minecraft:apply_options",
        state: State::Login,
        direction: Direction::Clientbound,
        ids: [None, None, None, Some(6), Some(6)],
    },
    KindInfo {
        name: "minecraft:hello",
        state: State::Login,
        direction: Direction::Serverbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:key",
        state: State::Login,
        direction: Direction::Serverbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:custom_query_answer",
        state: State::Login,
        direction: Direction::Serverbound,
        ids: [Some(2), Some(2), Some(2), Some(2), Some(2)],
    },
    KindInfo {
        name: "minecraft:login_acknowledged",
        state: State::Login,
        direction: Direction::Serverbound,
        ids: [Some(3), Some(3), Some(3), Some(3), Some(3)],
    },
    KindInfo {
        name: "minecraft:cookie_response",
        state: State::Login,
        direction: Direction::Serverbound,
        ids: [Some(4), Some(4), Some(4), Some(4), Some(4)],
    },
    KindInfo {
        name: "minecraft:options_applied",
        state: State::Login,
        direction: Direction::Serverbound,
        ids: [None, None, None, Some(5), Some(5)],
    },
    KindInfo {
        name: "minecraft:cookie_request",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:custom_payload",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:disconnect",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(2), Some(2), Some(2), Some(2), Some(2)],
    },
    KindInfo {
        name: "minecraft:finish_configuration",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(3), Some(3), Some(3), Some(3), Some(3)],
    },
    KindInfo {
        name: "minecraft:keep_alive",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(4), Some(4), Some(4), Some(4), Some(4)],
    },
    KindInfo {
        name: "minecraft:ping",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(5), Some(5), Some(5), Some(5), Some(5)],
    },
    KindInfo {
        name: "minecraft:reset_chat",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(6), Some(6), Some(6), Some(6), Some(6)],
    },
    KindInfo {
        name: "minecraft:registry_data",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(7), Some(7), Some(7), Some(7), Some(7)],
    },
    KindInfo {
        name: "minecraft:resource_pack_pop",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(8), Some(8), Some(8), Some(8), Some(8)],
    },
    KindInfo {
        name: "minecraft:resource_pack_push",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(9), Some(9), Some(9), Some(9), Some(9)],
    },
    KindInfo {
        name: "minecraft:store_cookie",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(10), Some(10), Some(11), Some(11), Some(11)],
    },
    KindInfo {
        name: "minecraft:transfer",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(11), Some(11), Some(12), Some(12), Some(12)],
    },
    KindInfo {
        name: "minecraft:update_enabled_features",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(12), Some(12), Some(13), Some(13), Some(13)],
    },
    KindInfo {
        name: "minecraft:update_tags",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(13), Some(13), Some(14), Some(14), Some(14)],
    },
    KindInfo {
        name: "minecraft:select_known_packs",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(14), Some(14), Some(15), Some(15), Some(15)],
    },
    KindInfo {
        name: "minecraft:custom_report_details",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(15), Some(15), Some(16), Some(16), Some(16)],
    },
    KindInfo {
        name: "minecraft:server_links",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(16), Some(16), Some(17), Some(17), Some(17)],
    },
    KindInfo {
        name: "minecraft:clear_dialog",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(17), Some(17), Some(18), Some(18), Some(18)],
    },
    KindInfo {
        name: "minecraft:show_dialog",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(18), Some(18), Some(19), Some(19), Some(19)],
    },
    KindInfo {
        name: "minecraft:code_of_conduct",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [Some(19), Some(19), Some(20), Some(20), Some(20)],
    },
    KindInfo {
        name: "minecraft:post_effects",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [None, None, Some(10), Some(10), Some(10)],
    },
    KindInfo {
        name: "minecraft:commands",
        state: State::Configuration,
        direction: Direction::Clientbound,
        ids: [None, None, None, Some(21), Some(21)],
    },
    KindInfo {
        name: "minecraft:client_information",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:cookie_response",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:custom_payload",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(2), Some(2), Some(2), Some(2), Some(2)],
    },
    KindInfo {
        name: "minecraft:finish_configuration",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(3), Some(3), Some(3), Some(3), Some(3)],
    },
    KindInfo {
        name: "minecraft:keep_alive",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(4), Some(4), Some(4), Some(4), Some(4)],
    },
    KindInfo {
        name: "minecraft:pong",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(5), Some(5), Some(5), Some(5), Some(5)],
    },
    KindInfo {
        name: "minecraft:resource_pack",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(6), Some(6), Some(6), Some(6), Some(6)],
    },
    KindInfo {
        name: "minecraft:select_known_packs",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(7), Some(7), Some(7), Some(7), Some(7)],
    },
    KindInfo {
        name: "minecraft:custom_click_action",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(8), Some(8), Some(8), Some(8), Some(8)],
    },
    KindInfo {
        name: "minecraft:accept_code_of_conduct",
        state: State::Configuration,
        direction: Direction::Serverbound,
        ids: [Some(9), Some(9), Some(9), Some(9), Some(9)],
    },
    KindInfo {
        name: "minecraft:bundle_delimiter",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:add_entity",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:animate",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(2), Some(2), Some(2), Some(3), Some(3)],
    },
    KindInfo {
        name: "minecraft:award_stats",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(3), Some(3), Some(3), Some(4), Some(4)],
    },
    KindInfo {
        name: "minecraft:block_changed_ack",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(4), Some(4), Some(4), Some(5), Some(5)],
    },
    KindInfo {
        name: "minecraft:block_destruction",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(5), Some(5), Some(5), Some(6), Some(6)],
    },
    KindInfo {
        name: "minecraft:block_entity_data",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(6), Some(6), Some(6), Some(7), Some(7)],
    },
    KindInfo {
        name: "minecraft:block_event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(7), Some(7), Some(7), Some(8), Some(8)],
    },
    KindInfo {
        name: "minecraft:block_update",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(8), Some(8), Some(8), Some(9), Some(9)],
    },
    KindInfo {
        name: "minecraft:boss_event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(9), Some(9), Some(9), Some(10), Some(10)],
    },
    KindInfo {
        name: "minecraft:change_difficulty",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(10), Some(10), Some(10), Some(11), Some(11)],
    },
    KindInfo {
        name: "minecraft:chunk_batch_finished",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(11), Some(11), Some(11), Some(12), Some(12)],
    },
    KindInfo {
        name: "minecraft:chunk_batch_start",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(12), Some(12), Some(12), Some(13), Some(13)],
    },
    KindInfo {
        name: "minecraft:chunks_biomes",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(13), Some(13), Some(13), Some(14), Some(14)],
    },
    KindInfo {
        name: "minecraft:clear_titles",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(14), Some(14), Some(14), Some(15), Some(15)],
    },
    KindInfo {
        name: "minecraft:command_suggestions",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(15), Some(15), Some(15), Some(16), Some(16)],
    },
    KindInfo {
        name: "minecraft:commands",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(16), Some(16), Some(16), Some(17), Some(17)],
    },
    KindInfo {
        name: "minecraft:container_close",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(17), Some(17), Some(17), Some(18), Some(18)],
    },
    KindInfo {
        name: "minecraft:container_set_content",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(18), Some(18), Some(18), Some(19), Some(19)],
    },
    KindInfo {
        name: "minecraft:container_set_data",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(19), Some(19), Some(19), Some(20), Some(20)],
    },
    KindInfo {
        name: "minecraft:container_set_slot",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(20), Some(20), Some(20), Some(21), Some(21)],
    },
    KindInfo {
        name: "minecraft:cookie_request",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(21), Some(21), Some(21), Some(22), Some(22)],
    },
    KindInfo {
        name: "minecraft:cooldown",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(22), Some(22), Some(22), Some(23), Some(23)],
    },
    KindInfo {
        name: "minecraft:custom_chat_completions",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(23), Some(23), Some(23), Some(24), Some(24)],
    },
    KindInfo {
        name: "minecraft:custom_payload",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(24), Some(24), Some(24), Some(25), Some(25)],
    },
    KindInfo {
        name: "minecraft:damage_event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(25), Some(25), Some(25), Some(26), Some(26)],
    },
    KindInfo {
        name: "minecraft:debug/block_value",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(26), Some(26), Some(26), Some(27), Some(27)],
    },
    KindInfo {
        name: "minecraft:debug/chunk_value",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(27), Some(27), Some(27), Some(28), Some(28)],
    },
    KindInfo {
        name: "minecraft:debug/entity_value",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(28), Some(28), Some(28), Some(29), Some(29)],
    },
    KindInfo {
        name: "minecraft:debug/event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(29), Some(29), Some(29), Some(30), Some(30)],
    },
    KindInfo {
        name: "minecraft:debug_sample",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(30), Some(30), Some(30), Some(31), Some(31)],
    },
    KindInfo {
        name: "minecraft:delete_chat",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(31), Some(31), Some(31), Some(32), Some(32)],
    },
    KindInfo {
        name: "minecraft:disconnect",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(32), Some(32), Some(32), Some(33), Some(33)],
    },
    KindInfo {
        name: "minecraft:disguised_chat",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(33), Some(33), Some(33), Some(34), Some(34)],
    },
    KindInfo {
        name: "minecraft:entity_event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(34), Some(34), Some(34), Some(35), Some(35)],
    },
    KindInfo {
        name: "minecraft:entity_position_sync",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(35), Some(35), Some(35), Some(36), Some(36)],
    },
    KindInfo {
        name: "minecraft:explode",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(36), Some(36), Some(36), Some(37), Some(37)],
    },
    KindInfo {
        name: "minecraft:forget_level_chunk",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(37), Some(37), Some(38), Some(39), Some(39)],
    },
    KindInfo {
        name: "minecraft:game_event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(38), Some(38), Some(39), Some(40), Some(40)],
    },
    KindInfo {
        name: "minecraft:game_rule_values",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(39), Some(39), Some(40), Some(41), Some(41)],
    },
    KindInfo {
        name: "minecraft:game_test_highlight_pos",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(40), Some(40), Some(41), Some(42), Some(42)],
    },
    KindInfo {
        name: "minecraft:mount_screen_open",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(41), Some(41), Some(42), Some(43), Some(43)],
    },
    KindInfo {
        name: "minecraft:hurt_animation",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(42), Some(42), Some(43), Some(44), Some(44)],
    },
    KindInfo {
        name: "minecraft:initialize_border",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(43), Some(43), Some(44), Some(45), Some(45)],
    },
    KindInfo {
        name: "minecraft:keep_alive",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(44), Some(44), Some(45), Some(46), Some(46)],
    },
    KindInfo {
        name: "minecraft:level_chunk_with_light",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(45), Some(45), Some(46), Some(47), Some(47)],
    },
    KindInfo {
        name: "minecraft:level_event",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(46), Some(46), Some(47), Some(48), Some(48)],
    },
    KindInfo {
        name: "minecraft:level_particles",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(47), Some(47), Some(48), Some(49), Some(49)],
    },
    KindInfo {
        name: "minecraft:light_update",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(48), Some(48), Some(49), Some(50), Some(50)],
    },
    KindInfo {
        name: "minecraft:login",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(49), Some(49), Some(50), Some(51), Some(51)],
    },
    KindInfo {
        name: "minecraft:low_disk_space_warning",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(50), Some(50), Some(51), Some(52), Some(52)],
    },
    KindInfo {
        name: "minecraft:map_item_data",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(51), Some(51), Some(52), Some(53), Some(53)],
    },
    KindInfo {
        name: "minecraft:merchant_offers",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(52), Some(52), Some(53), Some(54), Some(54)],
    },
    KindInfo {
        name: "minecraft:move_entity_pos",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(53), Some(53), Some(54), Some(55), Some(55)],
    },
    KindInfo {
        name: "minecraft:move_entity_pos_rot",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(54), Some(54), Some(55), Some(56), Some(56)],
    },
    KindInfo {
        name: "minecraft:move_minecart_along_track",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(55), Some(55), Some(56), Some(57), Some(57)],
    },
    KindInfo {
        name: "minecraft:move_entity_rot",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(56), Some(56), Some(57), Some(58), Some(58)],
    },
    KindInfo {
        name: "minecraft:move_vehicle",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(57), Some(57), Some(58), Some(59), Some(59)],
    },
    KindInfo {
        name: "minecraft:open_book",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(58), Some(58), Some(59), Some(60), Some(60)],
    },
    KindInfo {
        name: "minecraft:open_screen",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(59), Some(59), Some(60), Some(61), Some(61)],
    },
    KindInfo {
        name: "minecraft:open_sign_editor",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(60), Some(60), Some(61), Some(62), Some(62)],
    },
    KindInfo {
        name: "minecraft:ping",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(61), Some(61), Some(62), Some(63), Some(63)],
    },
    KindInfo {
        name: "minecraft:pong_response",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(62), Some(62), Some(63), Some(64), Some(64)],
    },
    KindInfo {
        name: "minecraft:place_ghost_recipe",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(63), Some(63), Some(64), Some(65), Some(65)],
    },
    KindInfo {
        name: "minecraft:player_abilities",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(64), Some(64), Some(65), Some(66), Some(66)],
    },
    KindInfo {
        name: "minecraft:player_chat",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(65), Some(65), Some(66), Some(67), Some(67)],
    },
    KindInfo {
        name: "minecraft:player_combat_end",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(66), Some(66), Some(67), Some(68), Some(68)],
    },
    KindInfo {
        name: "minecraft:player_combat_enter",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(67), Some(67), Some(68), Some(69), Some(69)],
    },
    KindInfo {
        name: "minecraft:player_combat_kill",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(68), Some(68), Some(69), Some(70), Some(70)],
    },
    KindInfo {
        name: "minecraft:player_info_remove",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(69), Some(69), Some(70), Some(71), Some(71)],
    },
    KindInfo {
        name: "minecraft:player_info_update",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(70), Some(70), Some(71), Some(72), Some(72)],
    },
    KindInfo {
        name: "minecraft:player_look_at",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(71), Some(71), Some(72), Some(73), Some(73)],
    },
    KindInfo {
        name: "minecraft:player_position",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(72), Some(72), Some(73), Some(74), Some(74)],
    },
    KindInfo {
        name: "minecraft:player_rotation",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(73), Some(73), Some(74), Some(75), Some(75)],
    },
    KindInfo {
        name: "minecraft:recipe_book_add",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(74), Some(74), Some(75), Some(76), Some(76)],
    },
    KindInfo {
        name: "minecraft:recipe_book_remove",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(75), Some(75), Some(76), Some(77), Some(77)],
    },
    KindInfo {
        name: "minecraft:recipe_book_settings",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(76), Some(76), Some(77), Some(78), Some(78)],
    },
    KindInfo {
        name: "minecraft:remove_entities",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(77), Some(77), Some(78), Some(79), Some(79)],
    },
    KindInfo {
        name: "minecraft:remove_mob_effect",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(78), Some(78), Some(79), Some(80), Some(80)],
    },
    KindInfo {
        name: "minecraft:reset_score",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(79), Some(79), Some(80), Some(81), Some(81)],
    },
    KindInfo {
        name: "minecraft:resource_pack_pop",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(80), Some(80), Some(81), Some(82), Some(82)],
    },
    KindInfo {
        name: "minecraft:resource_pack_push",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(81), Some(81), Some(82), Some(83), Some(83)],
    },
    KindInfo {
        name: "minecraft:respawn",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(82), Some(82), Some(84), Some(85), Some(85)],
    },
    KindInfo {
        name: "minecraft:rotate_head",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(83), Some(83), Some(85), Some(86), Some(86)],
    },
    KindInfo {
        name: "minecraft:section_blocks_update",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(84), Some(84), Some(86), Some(87), Some(87)],
    },
    KindInfo {
        name: "minecraft:select_advancements_tab",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(85), Some(85), Some(87), Some(88), Some(88)],
    },
    KindInfo {
        name: "minecraft:server_data",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(86), Some(86), Some(88), Some(89), Some(89)],
    },
    KindInfo {
        name: "minecraft:set_action_bar_text",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(87), Some(87), Some(89), Some(90), Some(90)],
    },
    KindInfo {
        name: "minecraft:set_border_center",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(88), Some(88), Some(90), Some(91), Some(91)],
    },
    KindInfo {
        name: "minecraft:set_border_lerp_size",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(89), Some(89), Some(91), Some(92), Some(92)],
    },
    KindInfo {
        name: "minecraft:set_border_size",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(90), Some(90), Some(92), Some(93), Some(93)],
    },
    KindInfo {
        name: "minecraft:set_border_warning_delay",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(91), Some(91), Some(93), Some(94), Some(94)],
    },
    KindInfo {
        name: "minecraft:set_border_warning_distance",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(92), Some(92), Some(94), Some(95), Some(95)],
    },
    KindInfo {
        name: "minecraft:set_camera",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(93), Some(93), Some(95), Some(96), Some(96)],
    },
    KindInfo {
        name: "minecraft:set_chunk_cache_center",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(94), Some(94), Some(96), Some(97), Some(97)],
    },
    KindInfo {
        name: "minecraft:set_chunk_cache_radius",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(95), Some(95), Some(97), Some(98), Some(98)],
    },
    KindInfo {
        name: "minecraft:set_cursor_item",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(96), Some(96), Some(98), Some(99), Some(99)],
    },
    KindInfo {
        name: "minecraft:set_default_spawn_position",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(97), Some(97), Some(99), Some(100), Some(100)],
    },
    KindInfo {
        name: "minecraft:set_display_objective",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(98), Some(98), Some(100), Some(101), Some(101)],
    },
    KindInfo {
        name: "minecraft:set_entity_data",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(99), Some(99), Some(101), Some(102), Some(102)],
    },
    KindInfo {
        name: "minecraft:set_entity_link",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(100), Some(100), Some(102), Some(103), Some(103)],
    },
    KindInfo {
        name: "minecraft:set_entity_motion",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(101), Some(101), Some(103), Some(104), Some(104)],
    },
    KindInfo {
        name: "minecraft:set_equipment",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(102), Some(102), Some(104), Some(105), Some(105)],
    },
    KindInfo {
        name: "minecraft:set_experience",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(103), Some(103), Some(105), Some(106), Some(106)],
    },
    KindInfo {
        name: "minecraft:set_health",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(104), Some(104), Some(106), Some(107), Some(107)],
    },
    KindInfo {
        name: "minecraft:set_held_slot",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(105), Some(105), Some(107), Some(108), Some(108)],
    },
    KindInfo {
        name: "minecraft:set_objective",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(106), Some(106), Some(108), Some(109), Some(109)],
    },
    KindInfo {
        name: "minecraft:set_passengers",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(107), Some(107), Some(109), Some(110), Some(110)],
    },
    KindInfo {
        name: "minecraft:set_player_inventory",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(108), Some(108), Some(110), Some(111), Some(111)],
    },
    KindInfo {
        name: "minecraft:set_player_team",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(109), Some(109), Some(111), Some(112), Some(112)],
    },
    KindInfo {
        name: "minecraft:set_score",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(110), Some(110), Some(112), Some(113), Some(113)],
    },
    KindInfo {
        name: "minecraft:set_simulation_distance",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(111), Some(111), Some(113), Some(114), Some(114)],
    },
    KindInfo {
        name: "minecraft:set_subtitle_text",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(112), Some(112), Some(114), Some(115), Some(115)],
    },
    KindInfo {
        name: "minecraft:set_time",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(113), Some(113), Some(115), Some(116), Some(116)],
    },
    KindInfo {
        name: "minecraft:set_title_text",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(114), Some(114), Some(116), Some(117), Some(117)],
    },
    KindInfo {
        name: "minecraft:set_titles_animation",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(115), Some(115), Some(117), Some(118), Some(118)],
    },
    KindInfo {
        name: "minecraft:sound_entity",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(116), Some(116), Some(118), Some(119), Some(119)],
    },
    KindInfo {
        name: "minecraft:sound",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(117), Some(117), Some(119), Some(120), Some(120)],
    },
    KindInfo {
        name: "minecraft:start_configuration",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(118), Some(118), Some(120), Some(121), Some(121)],
    },
    KindInfo {
        name: "minecraft:stop_sound",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(119), Some(119), Some(121), Some(122), Some(122)],
    },
    KindInfo {
        name: "minecraft:store_cookie",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(120), Some(120), Some(122), Some(123), Some(123)],
    },
    KindInfo {
        name: "minecraft:system_chat",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(121), Some(121), Some(124), Some(125), Some(125)],
    },
    KindInfo {
        name: "minecraft:tab_list",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(122), Some(122), Some(125), Some(126), Some(126)],
    },
    KindInfo {
        name: "minecraft:tag_query",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(123), Some(123), Some(126), Some(127), Some(127)],
    },
    KindInfo {
        name: "minecraft:take_item_entity",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(124), Some(124), Some(127), Some(128), Some(128)],
    },
    KindInfo {
        name: "minecraft:teleport_entity",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(125), Some(125), Some(128), Some(129), Some(129)],
    },
    KindInfo {
        name: "minecraft:test_instance_block_status",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(126), Some(126), Some(129), Some(130), Some(130)],
    },
    KindInfo {
        name: "minecraft:ticking_state",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(127), Some(127), Some(130), Some(131), Some(131)],
    },
    KindInfo {
        name: "minecraft:ticking_step",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(128), Some(128), Some(131), Some(132), Some(132)],
    },
    KindInfo {
        name: "minecraft:transfer",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(129), Some(129), Some(132), Some(133), Some(133)],
    },
    KindInfo {
        name: "minecraft:update_advancements",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(130), Some(130), Some(133), Some(134), Some(134)],
    },
    KindInfo {
        name: "minecraft:update_attributes",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(131), Some(131), Some(134), Some(135), Some(135)],
    },
    KindInfo {
        name: "minecraft:update_mob_effect",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(132), Some(132), Some(135), Some(136), Some(136)],
    },
    KindInfo {
        name: "minecraft:update_recipes",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(133), Some(133), Some(136), Some(137), Some(137)],
    },
    KindInfo {
        name: "minecraft:update_tags",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(134), Some(134), Some(137), Some(138), Some(138)],
    },
    KindInfo {
        name: "minecraft:projectile_power",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(135), Some(135), Some(138), Some(139), Some(139)],
    },
    KindInfo {
        name: "minecraft:custom_report_details",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(136), Some(136), Some(139), Some(140), Some(140)],
    },
    KindInfo {
        name: "minecraft:server_links",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(137), Some(137), Some(140), Some(141), Some(141)],
    },
    KindInfo {
        name: "minecraft:waypoint",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(138), Some(138), Some(141), Some(142), Some(142)],
    },
    KindInfo {
        name: "minecraft:clear_dialog",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(139), Some(139), Some(142), Some(143), Some(143)],
    },
    KindInfo {
        name: "minecraft:show_dialog",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [Some(140), Some(140), Some(143), Some(144), Some(144)],
    },
    KindInfo {
        name: "minecraft:add_transient_block",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [None, None, Some(37), Some(38), Some(38)],
    },
    KindInfo {
        name: "minecraft:post_effects",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [None, None, Some(83), Some(84), Some(84)],
    },
    KindInfo {
        name: "minecraft:swing_animation",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [None, None, Some(123), Some(124), Some(124)],
    },
    KindInfo {
        name: "minecraft:add_entity_motion",
        state: State::Play,
        direction: Direction::Clientbound,
        ids: [None, None, None, Some(2), Some(2)],
    },
    KindInfo {
        name: "minecraft:accept_teleportation",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(0), Some(0), Some(0), Some(0), Some(0)],
    },
    KindInfo {
        name: "minecraft:attack",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(1), Some(1), Some(1), Some(1), Some(1)],
    },
    KindInfo {
        name: "minecraft:block_entity_tag_query",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(2), Some(2), Some(2), Some(2), Some(2)],
    },
    KindInfo {
        name: "minecraft:bundle_item_selected",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(3), Some(3), Some(3), Some(3), Some(3)],
    },
    KindInfo {
        name: "minecraft:change_difficulty",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(4), Some(4), Some(4), Some(4), Some(4)],
    },
    KindInfo {
        name: "minecraft:change_game_mode",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(5), Some(5), Some(5), Some(5), Some(5)],
    },
    KindInfo {
        name: "minecraft:chat_ack",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(6), Some(6), Some(6), Some(6), Some(6)],
    },
    KindInfo {
        name: "minecraft:chat_command",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(7), Some(7), Some(7), Some(7), Some(7)],
    },
    KindInfo {
        name: "minecraft:chat_command_signed",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(8), Some(8), Some(8), Some(8), Some(8)],
    },
    KindInfo {
        name: "minecraft:chat",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(9), Some(9), Some(9), Some(9), Some(9)],
    },
    KindInfo {
        name: "minecraft:chat_session_update",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(10), Some(10), Some(10), Some(10), Some(10)],
    },
    KindInfo {
        name: "minecraft:chunk_batch_received",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(11), Some(11), Some(11), Some(11), Some(11)],
    },
    KindInfo {
        name: "minecraft:client_command",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(12), Some(12), Some(12), Some(12), Some(12)],
    },
    KindInfo {
        name: "minecraft:client_tick_end",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(13), Some(13), Some(13), Some(13), Some(13)],
    },
    KindInfo {
        name: "minecraft:client_information",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(14), Some(14), Some(14), Some(14), Some(14)],
    },
    KindInfo {
        name: "minecraft:command_suggestion",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(15), Some(15), Some(15), Some(15), Some(15)],
    },
    KindInfo {
        name: "minecraft:configuration_acknowledged",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(16), Some(16), Some(16), Some(16), Some(16)],
    },
    KindInfo {
        name: "minecraft:container_button_click",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(17), Some(17), Some(17), Some(17), Some(17)],
    },
    KindInfo {
        name: "minecraft:container_click",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(18), Some(18), Some(18), Some(18), Some(18)],
    },
    KindInfo {
        name: "minecraft:container_close",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(19), Some(19), Some(19), Some(19), Some(19)],
    },
    KindInfo {
        name: "minecraft:container_slot_state_changed",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(20), Some(20), Some(20), Some(20), Some(20)],
    },
    KindInfo {
        name: "minecraft:cookie_response",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(21), Some(21), Some(21), Some(21), Some(21)],
    },
    KindInfo {
        name: "minecraft:custom_payload",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(22), Some(22), Some(22), Some(22), Some(22)],
    },
    KindInfo {
        name: "minecraft:debug_subscription_request",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(23), Some(23), Some(23), Some(23), Some(23)],
    },
    KindInfo {
        name: "minecraft:edit_book",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(24), Some(24), Some(24), Some(24), Some(24)],
    },
    KindInfo {
        name: "minecraft:entity_tag_query",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(25), Some(25), Some(25), Some(25), Some(25)],
    },
    KindInfo {
        name: "minecraft:interact",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(26), Some(26), Some(26), Some(26), Some(26)],
    },
    KindInfo {
        name: "minecraft:jigsaw_generate",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(27), Some(27), Some(27), Some(27), Some(27)],
    },
    KindInfo {
        name: "minecraft:keep_alive",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(28), Some(28), Some(28), Some(28), Some(28)],
    },
    KindInfo {
        name: "minecraft:lock_difficulty",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(29), Some(29), Some(29), Some(29), Some(29)],
    },
    KindInfo {
        name: "minecraft:move_player_pos",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(30), Some(30), Some(30), Some(30), Some(30)],
    },
    KindInfo {
        name: "minecraft:move_player_pos_rot",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(31), Some(31), Some(31), Some(31), Some(31)],
    },
    KindInfo {
        name: "minecraft:move_player_rot",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(32), Some(32), Some(32), Some(32), Some(32)],
    },
    KindInfo {
        name: "minecraft:move_player_status_only",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(33), Some(33), Some(33), Some(33), Some(33)],
    },
    KindInfo {
        name: "minecraft:move_vehicle",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(34), Some(34), Some(34), Some(34), Some(34)],
    },
    KindInfo {
        name: "minecraft:paddle_boat",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(35), Some(35), Some(35), Some(35), Some(35)],
    },
    KindInfo {
        name: "minecraft:pick_item_from_block",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(36), Some(36), Some(36), Some(36), Some(36)],
    },
    KindInfo {
        name: "minecraft:pick_item_from_entity",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(37), Some(37), Some(37), Some(37), Some(37)],
    },
    KindInfo {
        name: "minecraft:ping_request",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(38), Some(38), Some(38), Some(38), Some(38)],
    },
    KindInfo {
        name: "minecraft:place_recipe",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(39), Some(39), Some(39), Some(39), Some(39)],
    },
    KindInfo {
        name: "minecraft:player_abilities",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(40), Some(40), Some(40), Some(40), Some(40)],
    },
    KindInfo {
        name: "minecraft:player_action",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(41), Some(41), Some(41), Some(41), Some(41)],
    },
    KindInfo {
        name: "minecraft:player_command",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(42), Some(42), Some(42), Some(42), Some(42)],
    },
    KindInfo {
        name: "minecraft:player_input",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(43), Some(43), Some(43), Some(43), Some(43)],
    },
    KindInfo {
        name: "minecraft:player_loaded",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(44), Some(44), Some(44), Some(44), Some(44)],
    },
    KindInfo {
        name: "minecraft:pong",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(45), Some(45), Some(45), Some(45), Some(45)],
    },
    KindInfo {
        name: "minecraft:recipe_book_change_settings",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(46), Some(46), Some(47), Some(47), Some(47)],
    },
    KindInfo {
        name: "minecraft:recipe_book_seen_recipe",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(47), Some(47), Some(48), Some(48), Some(48)],
    },
    KindInfo {
        name: "minecraft:rename_item",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(48), Some(48), Some(49), Some(49), Some(49)],
    },
    KindInfo {
        name: "minecraft:resource_pack",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(49), Some(49), Some(50), Some(50), Some(50)],
    },
    KindInfo {
        name: "minecraft:seen_advancements",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(50), Some(50), Some(51), Some(51), Some(51)],
    },
    KindInfo {
        name: "minecraft:select_trade",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(51), Some(51), Some(52), Some(52), Some(52)],
    },
    KindInfo {
        name: "minecraft:set_beacon",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(52), Some(52), Some(53), Some(53), Some(53)],
    },
    KindInfo {
        name: "minecraft:set_carried_item",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(53), Some(53), Some(54), Some(54), Some(54)],
    },
    KindInfo {
        name: "minecraft:set_command_block",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(54), Some(54), Some(55), Some(55), Some(55)],
    },
    KindInfo {
        name: "minecraft:set_command_minecart",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(55), Some(55), Some(56), Some(56), Some(56)],
    },
    KindInfo {
        name: "minecraft:set_creative_mode_slot",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(56), Some(56), Some(57), Some(57), Some(57)],
    },
    KindInfo {
        name: "minecraft:set_game_rule",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(57), Some(57), Some(58), Some(58), Some(58)],
    },
    KindInfo {
        name: "minecraft:set_jigsaw_block",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(58), Some(58), Some(59), Some(59), Some(59)],
    },
    KindInfo {
        name: "minecraft:set_structure_block",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(59), Some(59), Some(60), Some(60), Some(60)],
    },
    KindInfo {
        name: "minecraft:set_test_block",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(60), Some(60), Some(61), Some(61), Some(61)],
    },
    KindInfo {
        name: "minecraft:sign_update",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(61), Some(61), Some(62), Some(62), Some(62)],
    },
    KindInfo {
        name: "minecraft:spectate_entity",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(62), None, None, None, None],
    },
    KindInfo {
        name: "minecraft:swing",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(63), Some(63), None, None, None],
    },
    KindInfo {
        name: "minecraft:teleport_to_entity",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(64), Some(64), Some(64), Some(64), Some(64)],
    },
    KindInfo {
        name: "minecraft:test_instance_block_action",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(65), Some(65), Some(65), Some(65), Some(65)],
    },
    KindInfo {
        name: "minecraft:use_item_on",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(66), Some(66), Some(66), Some(66), Some(66)],
    },
    KindInfo {
        name: "minecraft:use_item",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(67), Some(67), Some(67), Some(67), Some(67)],
    },
    KindInfo {
        name: "minecraft:custom_click_action",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [Some(68), Some(68), Some(68), Some(68), Some(68)],
    },
    KindInfo {
        name: "minecraft:spectator_action",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [None, Some(62), Some(63), Some(63), Some(63)],
    },
    KindInfo {
        name: "minecraft:punch",
        state: State::Play,
        direction: Direction::Serverbound,
        ids: [None, None, Some(46), Some(46), Some(46)],
    },
];

pub mod handshake {
    pub mod serverbound {
        use super::super::PacketKind;

        pub const INTENTION: PacketKind = PacketKind(0);
    }
}

pub mod status {
    pub mod clientbound {
        use super::super::PacketKind;

        pub const STATUS_RESPONSE: PacketKind = PacketKind(1);
        pub const PONG_RESPONSE: PacketKind = PacketKind(2);
    }
    pub mod serverbound {
        use super::super::PacketKind;

        pub const STATUS_REQUEST: PacketKind = PacketKind(3);
        pub const PING_REQUEST: PacketKind = PacketKind(4);
    }
}

pub mod login {
    pub mod clientbound {
        use super::super::PacketKind;

        pub const LOGIN_DISCONNECT: PacketKind = PacketKind(5);
        pub const HELLO: PacketKind = PacketKind(6);
        pub const LOGIN_FINISHED: PacketKind = PacketKind(7);
        pub const LOGIN_COMPRESSION: PacketKind = PacketKind(8);
        pub const CUSTOM_QUERY: PacketKind = PacketKind(9);
        pub const COOKIE_REQUEST: PacketKind = PacketKind(10);
        pub const KEY: PacketKind = PacketKind(11);
        pub const SETUP_COMPRESSION: PacketKind = PacketKind(12);
        pub const APPLY_OPTIONS: PacketKind = PacketKind(13);
    }
    pub mod serverbound {
        use super::super::PacketKind;

        pub const HELLO: PacketKind = PacketKind(14);
        pub const KEY: PacketKind = PacketKind(15);
        pub const CUSTOM_QUERY_ANSWER: PacketKind = PacketKind(16);
        pub const LOGIN_ACKNOWLEDGED: PacketKind = PacketKind(17);
        pub const COOKIE_RESPONSE: PacketKind = PacketKind(18);
        pub const OPTIONS_APPLIED: PacketKind = PacketKind(19);
    }
}

pub mod configuration {
    pub mod clientbound {
        use super::super::PacketKind;

        pub const COOKIE_REQUEST: PacketKind = PacketKind(20);
        pub const CUSTOM_PAYLOAD: PacketKind = PacketKind(21);
        pub const DISCONNECT: PacketKind = PacketKind(22);
        pub const FINISH_CONFIGURATION: PacketKind = PacketKind(23);
        pub const KEEP_ALIVE: PacketKind = PacketKind(24);
        pub const PING: PacketKind = PacketKind(25);
        pub const RESET_CHAT: PacketKind = PacketKind(26);
        pub const REGISTRY_DATA: PacketKind = PacketKind(27);
        pub const RESOURCE_PACK_POP: PacketKind = PacketKind(28);
        pub const RESOURCE_PACK_PUSH: PacketKind = PacketKind(29);
        pub const STORE_COOKIE: PacketKind = PacketKind(30);
        pub const TRANSFER: PacketKind = PacketKind(31);
        pub const UPDATE_ENABLED_FEATURES: PacketKind = PacketKind(32);
        pub const UPDATE_TAGS: PacketKind = PacketKind(33);
        pub const SELECT_KNOWN_PACKS: PacketKind = PacketKind(34);
        pub const CUSTOM_REPORT_DETAILS: PacketKind = PacketKind(35);
        pub const SERVER_LINKS: PacketKind = PacketKind(36);
        pub const CLEAR_DIALOG: PacketKind = PacketKind(37);
        pub const SHOW_DIALOG: PacketKind = PacketKind(38);
        pub const CODE_OF_CONDUCT: PacketKind = PacketKind(39);
        pub const POST_EFFECTS: PacketKind = PacketKind(40);
        pub const COMMANDS: PacketKind = PacketKind(41);
    }
    pub mod serverbound {
        use super::super::PacketKind;

        pub const CLIENT_INFORMATION: PacketKind = PacketKind(42);
        pub const COOKIE_RESPONSE: PacketKind = PacketKind(43);
        pub const CUSTOM_PAYLOAD: PacketKind = PacketKind(44);
        pub const FINISH_CONFIGURATION: PacketKind = PacketKind(45);
        pub const KEEP_ALIVE: PacketKind = PacketKind(46);
        pub const PONG: PacketKind = PacketKind(47);
        pub const RESOURCE_PACK: PacketKind = PacketKind(48);
        pub const SELECT_KNOWN_PACKS: PacketKind = PacketKind(49);
        pub const CUSTOM_CLICK_ACTION: PacketKind = PacketKind(50);
        pub const ACCEPT_CODE_OF_CONDUCT: PacketKind = PacketKind(51);
    }
}

pub mod play {
    pub mod clientbound {
        use super::super::PacketKind;

        pub const BUNDLE_DELIMITER: PacketKind = PacketKind(52);
        pub const ADD_ENTITY: PacketKind = PacketKind(53);
        pub const ANIMATE: PacketKind = PacketKind(54);
        pub const AWARD_STATS: PacketKind = PacketKind(55);
        pub const BLOCK_CHANGED_ACK: PacketKind = PacketKind(56);
        pub const BLOCK_DESTRUCTION: PacketKind = PacketKind(57);
        pub const BLOCK_ENTITY_DATA: PacketKind = PacketKind(58);
        pub const BLOCK_EVENT: PacketKind = PacketKind(59);
        pub const BLOCK_UPDATE: PacketKind = PacketKind(60);
        pub const BOSS_EVENT: PacketKind = PacketKind(61);
        pub const CHANGE_DIFFICULTY: PacketKind = PacketKind(62);
        pub const CHUNK_BATCH_FINISHED: PacketKind = PacketKind(63);
        pub const CHUNK_BATCH_START: PacketKind = PacketKind(64);
        pub const CHUNKS_BIOMES: PacketKind = PacketKind(65);
        pub const CLEAR_TITLES: PacketKind = PacketKind(66);
        pub const COMMAND_SUGGESTIONS: PacketKind = PacketKind(67);
        pub const COMMANDS: PacketKind = PacketKind(68);
        pub const CONTAINER_CLOSE: PacketKind = PacketKind(69);
        pub const CONTAINER_SET_CONTENT: PacketKind = PacketKind(70);
        pub const CONTAINER_SET_DATA: PacketKind = PacketKind(71);
        pub const CONTAINER_SET_SLOT: PacketKind = PacketKind(72);
        pub const COOKIE_REQUEST: PacketKind = PacketKind(73);
        pub const COOLDOWN: PacketKind = PacketKind(74);
        pub const CUSTOM_CHAT_COMPLETIONS: PacketKind = PacketKind(75);
        pub const CUSTOM_PAYLOAD: PacketKind = PacketKind(76);
        pub const DAMAGE_EVENT: PacketKind = PacketKind(77);
        pub const DEBUG_BLOCK_VALUE: PacketKind = PacketKind(78);
        pub const DEBUG_CHUNK_VALUE: PacketKind = PacketKind(79);
        pub const DEBUG_ENTITY_VALUE: PacketKind = PacketKind(80);
        pub const DEBUG_EVENT: PacketKind = PacketKind(81);
        pub const DEBUG_SAMPLE: PacketKind = PacketKind(82);
        pub const DELETE_CHAT: PacketKind = PacketKind(83);
        pub const DISCONNECT: PacketKind = PacketKind(84);
        pub const DISGUISED_CHAT: PacketKind = PacketKind(85);
        pub const ENTITY_EVENT: PacketKind = PacketKind(86);
        pub const ENTITY_POSITION_SYNC: PacketKind = PacketKind(87);
        pub const EXPLODE: PacketKind = PacketKind(88);
        pub const FORGET_LEVEL_CHUNK: PacketKind = PacketKind(89);
        pub const GAME_EVENT: PacketKind = PacketKind(90);
        pub const GAME_RULE_VALUES: PacketKind = PacketKind(91);
        pub const GAME_TEST_HIGHLIGHT_POS: PacketKind = PacketKind(92);
        pub const MOUNT_SCREEN_OPEN: PacketKind = PacketKind(93);
        pub const HURT_ANIMATION: PacketKind = PacketKind(94);
        pub const INITIALIZE_BORDER: PacketKind = PacketKind(95);
        pub const KEEP_ALIVE: PacketKind = PacketKind(96);
        pub const LEVEL_CHUNK_WITH_LIGHT: PacketKind = PacketKind(97);
        pub const LEVEL_EVENT: PacketKind = PacketKind(98);
        pub const LEVEL_PARTICLES: PacketKind = PacketKind(99);
        pub const LIGHT_UPDATE: PacketKind = PacketKind(100);
        pub const LOGIN: PacketKind = PacketKind(101);
        pub const LOW_DISK_SPACE_WARNING: PacketKind = PacketKind(102);
        pub const MAP_ITEM_DATA: PacketKind = PacketKind(103);
        pub const MERCHANT_OFFERS: PacketKind = PacketKind(104);
        pub const MOVE_ENTITY_POS: PacketKind = PacketKind(105);
        pub const MOVE_ENTITY_POS_ROT: PacketKind = PacketKind(106);
        pub const MOVE_MINECART_ALONG_TRACK: PacketKind = PacketKind(107);
        pub const MOVE_ENTITY_ROT: PacketKind = PacketKind(108);
        pub const MOVE_VEHICLE: PacketKind = PacketKind(109);
        pub const OPEN_BOOK: PacketKind = PacketKind(110);
        pub const OPEN_SCREEN: PacketKind = PacketKind(111);
        pub const OPEN_SIGN_EDITOR: PacketKind = PacketKind(112);
        pub const PING: PacketKind = PacketKind(113);
        pub const PONG_RESPONSE: PacketKind = PacketKind(114);
        pub const PLACE_GHOST_RECIPE: PacketKind = PacketKind(115);
        pub const PLAYER_ABILITIES: PacketKind = PacketKind(116);
        pub const PLAYER_CHAT: PacketKind = PacketKind(117);
        pub const PLAYER_COMBAT_END: PacketKind = PacketKind(118);
        pub const PLAYER_COMBAT_ENTER: PacketKind = PacketKind(119);
        pub const PLAYER_COMBAT_KILL: PacketKind = PacketKind(120);
        pub const PLAYER_INFO_REMOVE: PacketKind = PacketKind(121);
        pub const PLAYER_INFO_UPDATE: PacketKind = PacketKind(122);
        pub const PLAYER_LOOK_AT: PacketKind = PacketKind(123);
        pub const PLAYER_POSITION: PacketKind = PacketKind(124);
        pub const PLAYER_ROTATION: PacketKind = PacketKind(125);
        pub const RECIPE_BOOK_ADD: PacketKind = PacketKind(126);
        pub const RECIPE_BOOK_REMOVE: PacketKind = PacketKind(127);
        pub const RECIPE_BOOK_SETTINGS: PacketKind = PacketKind(128);
        pub const REMOVE_ENTITIES: PacketKind = PacketKind(129);
        pub const REMOVE_MOB_EFFECT: PacketKind = PacketKind(130);
        pub const RESET_SCORE: PacketKind = PacketKind(131);
        pub const RESOURCE_PACK_POP: PacketKind = PacketKind(132);
        pub const RESOURCE_PACK_PUSH: PacketKind = PacketKind(133);
        pub const RESPAWN: PacketKind = PacketKind(134);
        pub const ROTATE_HEAD: PacketKind = PacketKind(135);
        pub const SECTION_BLOCKS_UPDATE: PacketKind = PacketKind(136);
        pub const SELECT_ADVANCEMENTS_TAB: PacketKind = PacketKind(137);
        pub const SERVER_DATA: PacketKind = PacketKind(138);
        pub const SET_ACTION_BAR_TEXT: PacketKind = PacketKind(139);
        pub const SET_BORDER_CENTER: PacketKind = PacketKind(140);
        pub const SET_BORDER_LERP_SIZE: PacketKind = PacketKind(141);
        pub const SET_BORDER_SIZE: PacketKind = PacketKind(142);
        pub const SET_BORDER_WARNING_DELAY: PacketKind = PacketKind(143);
        pub const SET_BORDER_WARNING_DISTANCE: PacketKind = PacketKind(144);
        pub const SET_CAMERA: PacketKind = PacketKind(145);
        pub const SET_CHUNK_CACHE_CENTER: PacketKind = PacketKind(146);
        pub const SET_CHUNK_CACHE_RADIUS: PacketKind = PacketKind(147);
        pub const SET_CURSOR_ITEM: PacketKind = PacketKind(148);
        pub const SET_DEFAULT_SPAWN_POSITION: PacketKind = PacketKind(149);
        pub const SET_DISPLAY_OBJECTIVE: PacketKind = PacketKind(150);
        pub const SET_ENTITY_DATA: PacketKind = PacketKind(151);
        pub const SET_ENTITY_LINK: PacketKind = PacketKind(152);
        pub const SET_ENTITY_MOTION: PacketKind = PacketKind(153);
        pub const SET_EQUIPMENT: PacketKind = PacketKind(154);
        pub const SET_EXPERIENCE: PacketKind = PacketKind(155);
        pub const SET_HEALTH: PacketKind = PacketKind(156);
        pub const SET_HELD_SLOT: PacketKind = PacketKind(157);
        pub const SET_OBJECTIVE: PacketKind = PacketKind(158);
        pub const SET_PASSENGERS: PacketKind = PacketKind(159);
        pub const SET_PLAYER_INVENTORY: PacketKind = PacketKind(160);
        pub const SET_PLAYER_TEAM: PacketKind = PacketKind(161);
        pub const SET_SCORE: PacketKind = PacketKind(162);
        pub const SET_SIMULATION_DISTANCE: PacketKind = PacketKind(163);
        pub const SET_SUBTITLE_TEXT: PacketKind = PacketKind(164);
        pub const SET_TIME: PacketKind = PacketKind(165);
        pub const SET_TITLE_TEXT: PacketKind = PacketKind(166);
        pub const SET_TITLES_ANIMATION: PacketKind = PacketKind(167);
        pub const SOUND_ENTITY: PacketKind = PacketKind(168);
        pub const SOUND: PacketKind = PacketKind(169);
        pub const START_CONFIGURATION: PacketKind = PacketKind(170);
        pub const STOP_SOUND: PacketKind = PacketKind(171);
        pub const STORE_COOKIE: PacketKind = PacketKind(172);
        pub const SYSTEM_CHAT: PacketKind = PacketKind(173);
        pub const TAB_LIST: PacketKind = PacketKind(174);
        pub const TAG_QUERY: PacketKind = PacketKind(175);
        pub const TAKE_ITEM_ENTITY: PacketKind = PacketKind(176);
        pub const TELEPORT_ENTITY: PacketKind = PacketKind(177);
        pub const TEST_INSTANCE_BLOCK_STATUS: PacketKind = PacketKind(178);
        pub const TICKING_STATE: PacketKind = PacketKind(179);
        pub const TICKING_STEP: PacketKind = PacketKind(180);
        pub const TRANSFER: PacketKind = PacketKind(181);
        pub const UPDATE_ADVANCEMENTS: PacketKind = PacketKind(182);
        pub const UPDATE_ATTRIBUTES: PacketKind = PacketKind(183);
        pub const UPDATE_MOB_EFFECT: PacketKind = PacketKind(184);
        pub const UPDATE_RECIPES: PacketKind = PacketKind(185);
        pub const UPDATE_TAGS: PacketKind = PacketKind(186);
        pub const PROJECTILE_POWER: PacketKind = PacketKind(187);
        pub const CUSTOM_REPORT_DETAILS: PacketKind = PacketKind(188);
        pub const SERVER_LINKS: PacketKind = PacketKind(189);
        pub const WAYPOINT: PacketKind = PacketKind(190);
        pub const CLEAR_DIALOG: PacketKind = PacketKind(191);
        pub const SHOW_DIALOG: PacketKind = PacketKind(192);
        pub const ADD_TRANSIENT_BLOCK: PacketKind = PacketKind(193);
        pub const POST_EFFECTS: PacketKind = PacketKind(194);
        pub const SWING_ANIMATION: PacketKind = PacketKind(195);
        pub const ADD_ENTITY_MOTION: PacketKind = PacketKind(196);
    }
    pub mod serverbound {
        use super::super::PacketKind;

        pub const ACCEPT_TELEPORTATION: PacketKind = PacketKind(197);
        pub const ATTACK: PacketKind = PacketKind(198);
        pub const BLOCK_ENTITY_TAG_QUERY: PacketKind = PacketKind(199);
        pub const BUNDLE_ITEM_SELECTED: PacketKind = PacketKind(200);
        pub const CHANGE_DIFFICULTY: PacketKind = PacketKind(201);
        pub const CHANGE_GAME_MODE: PacketKind = PacketKind(202);
        pub const CHAT_ACK: PacketKind = PacketKind(203);
        pub const CHAT_COMMAND: PacketKind = PacketKind(204);
        pub const CHAT_COMMAND_SIGNED: PacketKind = PacketKind(205);
        pub const CHAT: PacketKind = PacketKind(206);
        pub const CHAT_SESSION_UPDATE: PacketKind = PacketKind(207);
        pub const CHUNK_BATCH_RECEIVED: PacketKind = PacketKind(208);
        pub const CLIENT_COMMAND: PacketKind = PacketKind(209);
        pub const CLIENT_TICK_END: PacketKind = PacketKind(210);
        pub const CLIENT_INFORMATION: PacketKind = PacketKind(211);
        pub const COMMAND_SUGGESTION: PacketKind = PacketKind(212);
        pub const CONFIGURATION_ACKNOWLEDGED: PacketKind = PacketKind(213);
        pub const CONTAINER_BUTTON_CLICK: PacketKind = PacketKind(214);
        pub const CONTAINER_CLICK: PacketKind = PacketKind(215);
        pub const CONTAINER_CLOSE: PacketKind = PacketKind(216);
        pub const CONTAINER_SLOT_STATE_CHANGED: PacketKind = PacketKind(217);
        pub const COOKIE_RESPONSE: PacketKind = PacketKind(218);
        pub const CUSTOM_PAYLOAD: PacketKind = PacketKind(219);
        pub const DEBUG_SUBSCRIPTION_REQUEST: PacketKind = PacketKind(220);
        pub const EDIT_BOOK: PacketKind = PacketKind(221);
        pub const ENTITY_TAG_QUERY: PacketKind = PacketKind(222);
        pub const INTERACT: PacketKind = PacketKind(223);
        pub const JIGSAW_GENERATE: PacketKind = PacketKind(224);
        pub const KEEP_ALIVE: PacketKind = PacketKind(225);
        pub const LOCK_DIFFICULTY: PacketKind = PacketKind(226);
        pub const MOVE_PLAYER_POS: PacketKind = PacketKind(227);
        pub const MOVE_PLAYER_POS_ROT: PacketKind = PacketKind(228);
        pub const MOVE_PLAYER_ROT: PacketKind = PacketKind(229);
        pub const MOVE_PLAYER_STATUS_ONLY: PacketKind = PacketKind(230);
        pub const MOVE_VEHICLE: PacketKind = PacketKind(231);
        pub const PADDLE_BOAT: PacketKind = PacketKind(232);
        pub const PICK_ITEM_FROM_BLOCK: PacketKind = PacketKind(233);
        pub const PICK_ITEM_FROM_ENTITY: PacketKind = PacketKind(234);
        pub const PING_REQUEST: PacketKind = PacketKind(235);
        pub const PLACE_RECIPE: PacketKind = PacketKind(236);
        pub const PLAYER_ABILITIES: PacketKind = PacketKind(237);
        pub const PLAYER_ACTION: PacketKind = PacketKind(238);
        pub const PLAYER_COMMAND: PacketKind = PacketKind(239);
        pub const PLAYER_INPUT: PacketKind = PacketKind(240);
        pub const PLAYER_LOADED: PacketKind = PacketKind(241);
        pub const PONG: PacketKind = PacketKind(242);
        pub const RECIPE_BOOK_CHANGE_SETTINGS: PacketKind = PacketKind(243);
        pub const RECIPE_BOOK_SEEN_RECIPE: PacketKind = PacketKind(244);
        pub const RENAME_ITEM: PacketKind = PacketKind(245);
        pub const RESOURCE_PACK: PacketKind = PacketKind(246);
        pub const SEEN_ADVANCEMENTS: PacketKind = PacketKind(247);
        pub const SELECT_TRADE: PacketKind = PacketKind(248);
        pub const SET_BEACON: PacketKind = PacketKind(249);
        pub const SET_CARRIED_ITEM: PacketKind = PacketKind(250);
        pub const SET_COMMAND_BLOCK: PacketKind = PacketKind(251);
        pub const SET_COMMAND_MINECART: PacketKind = PacketKind(252);
        pub const SET_CREATIVE_MODE_SLOT: PacketKind = PacketKind(253);
        pub const SET_GAME_RULE: PacketKind = PacketKind(254);
        pub const SET_JIGSAW_BLOCK: PacketKind = PacketKind(255);
        pub const SET_STRUCTURE_BLOCK: PacketKind = PacketKind(256);
        pub const SET_TEST_BLOCK: PacketKind = PacketKind(257);
        pub const SIGN_UPDATE: PacketKind = PacketKind(258);
        pub const SPECTATE_ENTITY: PacketKind = PacketKind(259);
        pub const SWING: PacketKind = PacketKind(260);
        pub const TELEPORT_TO_ENTITY: PacketKind = PacketKind(261);
        pub const TEST_INSTANCE_BLOCK_ACTION: PacketKind = PacketKind(262);
        pub const USE_ITEM_ON: PacketKind = PacketKind(263);
        pub const USE_ITEM: PacketKind = PacketKind(264);
        pub const CUSTOM_CLICK_ACTION: PacketKind = PacketKind(265);
        pub const SPECTATOR_ACTION: PacketKind = PacketKind(266);
        pub const PUNCH: PacketKind = PacketKind(267);
    }
}
