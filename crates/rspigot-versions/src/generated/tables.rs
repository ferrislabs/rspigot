use crate::table::{Range, RegistryTables, Tables};
use rspigot_protocol::Protocol;

const V26_1_BLOCK_STATES: &[Range] = &[
    Range::new(0, 27, 0),
    Range::new(27, 1, -2),
    Range::new(28, 58, -1),
    Range::new(86, 2, -43),
    Range::new(88, 78, -3),
    Range::new(166, 3, -9),
    Range::new(169, 35, -6),
    Range::new(204, 3, -15),
    Range::new(207, 27, -9),
    Range::new(234, 3, -212),
    Range::new(237, 27, -12),
    Range::new(264, 3, -18),
    Range::new(267, 252, -15),
    Range::new(519, 28, -127),
    Range::new(547, 28, -155),
    Range::new(575, 28, -267),
    Range::new(603, 1683, -99),
    Range::new(2286, 16, -291),
    Range::new(2302, 65, -115),
    Range::new(2367, 1, 18664),
    Range::new(2368, 57, -116),
    Range::new(2425, 80, 13511),
    Range::new(2505, 80, 9467),
    Range::new(2585, 80, 12131),
    Range::new(2665, 80, 10049),
    Range::new(2745, 80, 9707),
    Range::new(2825, 80, 12791),
    Range::new(2905, 80, 9147),
    Range::new(2985, 80, 25353),
    Range::new(3065, 80, 12711),
    Range::new(3145, 80, 18241),
    Range::new(3225, 80, 11491),
    Range::new(3305, 80, 9489),
    Range::new(3385, 80, 8747),
    Range::new(3465, 80, 11991),
    Range::new(3545, 80, 12631),
    Range::new(3625, 80, 19032),
    Range::new(3705, 6, 12753),
    Range::new(3711, 6, 9643),
    Range::new(3717, 6, 9757),
    Range::new(3723, 6, 9157),
    Range::new(3729, 6, 9661),
    Range::new(3735, 6, 12705),
    Range::new(3741, 6, 9619),
    Range::new(3747, 6, 24671),
    Range::new(3753, 6, 9643),
    Range::new(3759, 6, 17281),
    Range::new(3765, 6, 9709),
    Range::new(3771, 6, 9115),
    Range::new(3777, 6, 9589),
    Range::new(3783, 6, 12645),
    Range::new(3789, 6, 12687),
    Range::new(3795, 6, 18942),
    Range::new(3801, 931, -1492),
    Range::new(4732, 2447, -1556),
    Range::new(7179, 32, -1620),
    Range::new(7211, 276, -1588),
    Range::new(7487, 8, -1604),
    Range::new(7495, 712, -1596),
    Range::new(8207, 64, -1852),
    Range::new(8271, 136, -1660),
    Range::new(8407, 8, -1676),
    Range::new(8415, 132, -1668),
    Range::new(8547, 2, -1672),
    Range::new(8549, 811, -1670),
    Range::new(9360, 64, -1798),
    Range::new(9424, 1803, -1734),
    Range::new(11227, 1, -1741),
    Range::new(11228, 1, -1743),
    Range::new(11229, 1, -1741),
    Range::new(11230, 1, -1743),
    Range::new(11231, 1, -1741),
    Range::new(11232, 1, -1743),
    Range::new(11233, 1, -1741),
    Range::new(11234, 1, -1743),
    Range::new(11235, 1146, -1742),
    Range::new(12381, 253, -1743),
    Range::new(12634, 24, -1791),
    Range::new(12658, 1481, -1767),
    Range::new(14139, 80, -1927),
    Range::new(14219, 1012, -1847),
    Range::new(15231, 6, -1859),
    Range::new(15237, 18, -1853),
    Range::new(15255, 66, -1847),
    Range::new(15321, 1, -1841),
    Range::new(15322, 6, -1920),
    Range::new(15328, 259, -1847),
    Range::new(15587, 32, -1911),
    Range::new(15619, 288, -1879),
    Range::new(15907, 32, -1943),
    Range::new(15939, 544, -1911),
    Range::new(16483, 64, -2039),
    Range::new(16547, 141, -1975),
    Range::new(16688, 6, -3214),
    Range::new(16694, 333, -1981),
    Range::new(17027, 80, -1091),
    Range::new(17107, 80, -5135),
    Range::new(17187, 80, -2471),
    Range::new(17267, 80, -4553),
    Range::new(17347, 80, -4895),
    Range::new(17427, 80, -1811),
    Range::new(17507, 80, -5455),
    Range::new(17587, 80, 10751),
    Range::new(17667, 80, -1891),
    Range::new(17747, 80, 3639),
    Range::new(17827, 80, -3111),
    Range::new(17907, 80, -5113),
    Range::new(17987, 80, -5855),
    Range::new(18067, 80, -2611),
    Range::new(18147, 80, -1971),
    Range::new(18227, 80, 4430),
    Range::new(18307, 6, -1849),
    Range::new(18313, 6, -4959),
    Range::new(18319, 6, -4845),
    Range::new(18325, 6, -5445),
    Range::new(18331, 6, -4941),
    Range::new(18337, 6, -1897),
    Range::new(18343, 6, -4983),
    Range::new(18349, 6, 10069),
    Range::new(18355, 6, -4959),
    Range::new(18361, 6, 2679),
    Range::new(18367, 6, -4893),
    Range::new(18373, 6, -5487),
    Range::new(18379, 6, -5013),
    Range::new(18385, 6, -1957),
    Range::new(18391, 6, -1915),
    Range::new(18397, 6, 4340),
    Range::new(18403, 9641, -3357),
    Range::new(28044, 1, -13010),
    Range::new(28045, 1, 1534),
    Range::new(28046, 1, 1533),
    Range::new(28047, 1, 1532),
    Range::new(28048, 1, 1531),
    Range::new(28049, 1, 1530),
    Range::new(28050, 6, -14642),
    Range::new(28056, 80, -18563),
    Range::new(28136, 324, -8402),
    Range::new(28460, 1, -14979),
    Range::new(28461, 6, -12009),
    Range::new(28467, 80, -12611),
    Range::new(28547, 324, -8813),
    Range::new(28871, 1, -14075),
    Range::new(28872, 6, -12426),
    Range::new(28878, 80, -13182),
    Range::new(28958, 324, -8900),
    Range::new(29282, 1, -28703),
    Range::new(29283, 1, -14239),
    Range::new(29284, 6, -15852),
    Range::new(29290, 80, -20612),
    Range::new(29370, 324, -12876),
    Range::new(29694, 1, -18236),
    Range::new(29695, 6, -20692),
    Range::new(29701, 80, -20778),
    Range::new(29781, 324, -20772),
    Range::new(30105, 1, -27765),
    Range::new(30106, 6, -16674),
    Range::new(30112, 80, -21434),
    Range::new(30192, 324, -13698),
    Range::new(30516, 1, -21183),
    Range::new(30517, 626, -5830),
    Range::new(31143, 1, -5472),
    Range::new(31144, 1, -5471),
    Range::new(31145, 1, -5473),
    Range::new(31146, 1, -5472),
    Range::new(31147, 2, -5834),
    Range::new(31149, 1, -5831),
    Range::new(31150, 1, -5833),
    Range::new(31151, 1, -5835),
    Range::new(31152, 1, -5837),
    Range::new(31153, 1, -5475),
    Range::new(31154, 1, -5477),
    Range::new(31155, 1, -5479),
    Range::new(31156, 1, -5481),
    Range::new(31157, 1, -5835),
    Range::new(31158, 1, -5837),
    Range::new(31159, 1, -5839),
    Range::new(31160, 1, -5841),
    Range::new(31161, 1, -5835),
    Range::new(31162, 1, -5837),
    Range::new(31163, 1, -5839),
    Range::new(31164, 1, -5841),
    Range::new(31165, 80, -5598),
    Range::new(31245, 80, -5758),
    Range::new(31325, 80, -5918),
    Range::new(31405, 80, -6078),
    Range::new(31485, 80, -5566),
    Range::new(31565, 80, -5726),
    Range::new(31645, 80, -5886),
    Range::new(31725, 80, -6046),
    Range::new(31805, 6, -6140),
    Range::new(31811, 6, -6152),
    Range::new(31817, 6, -6164),
    Range::new(31823, 6, -6176),
    Range::new(31829, 6, -5812),
    Range::new(31835, 6, -5824),
    Range::new(31841, 6, -5836),
    Range::new(31847, 6, -5848),
    Range::new(31853, 128, -5830),
    Range::new(31981, 64, -5766),
    Range::new(32045, 64, -5894),
    Range::new(32109, 128, -5830),
    Range::new(32237, 64, -5766),
    Range::new(32301, 64, -5894),
    Range::new(32365, 128, -5830),
    Range::new(32493, 64, -5766),
    Range::new(32557, 64, -5894),
    Range::new(32621, 128, -5830),
    Range::new(32749, 64, -5766),
    Range::new(32813, 64, -5894),
    Range::new(32877, 688, -5830),
    Range::new(33565, 1, -5810),
    Range::new(33566, 20, -5831),
    Range::new(33586, 20, -5851),
    Range::new(33606, 2117, -5850),
];

const V26_1_ACTIVITY_TO_CLIENT: &[Range] = &[Range::new(0, 26, 0)];

const V26_1_ACTIVITY_TO_REFERENCE: &[Range] = &[Range::new(0, 26, 0)];

const V26_1_ATTRIBUTE_TO_CLIENT: &[Range] = &[
    Range::new(1, 5, -1),
    Range::new(7, 2, -2),
    Range::new(10, 7, -3),
    Range::new(18, 9, -4),
    Range::new(28, 12, -5),
];

const V26_1_ATTRIBUTE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 5, 1),
    Range::new(5, 2, 2),
    Range::new(7, 7, 3),
    Range::new(14, 9, 4),
    Range::new(23, 12, 5),
];

const V26_1_BLOCK_TO_CLIENT: &[Range] = &[
    Range::new(0, 23, 0),
    Range::new(23, 1, -2),
    Range::new(24, 11, -1),
    Range::new(35, 1, -3),
    Range::new(36, 24, -2),
    Range::new(60, 1, -4),
    Range::new(61, 12, -3),
    Range::new(73, 1, -6),
    Range::new(74, 9, -4),
    Range::new(83, 1, -63),
    Range::new(84, 9, -5),
    Range::new(93, 1, -7),
    Range::new(94, 9, -6),
    Range::new(103, 1, -10),
    Range::new(104, 1, -11),
    Range::new(105, 1, -15),
    Range::new(106, 29, -9),
    Range::new(135, 1, -21),
    Range::new(136, 8, -10),
    Range::new(144, 1, 738),
    Range::new(145, 22, -11),
    Range::new(167, 1, 638),
    Range::new(168, 1, 348),
    Range::new(169, 1, 491),
    Range::new(170, 1, 361),
    Range::new(171, 1, 351),
    Range::new(172, 1, 629),
    Range::new(173, 1, 344),
    Range::new(174, 1, 955),
    Range::new(175, 1, 628),
    Range::new(176, 1, 720),
    Range::new(177, 1, 483),
    Range::new(178, 1, 354),
    Range::new(179, 1, 339),
    Range::new(180, 1, 619),
    Range::new(181, 1, 627),
    Range::new(182, 1, 754),
    Range::new(183, 1, 635),
    Range::new(184, 1, 419),
    Range::new(185, 1, 438),
    Range::new(186, 1, 348),
    Range::new(187, 1, 422),
    Range::new(188, 1, 627),
    Range::new(189, 1, 415),
    Range::new(190, 1, 940),
    Range::new(191, 1, 419),
    Range::new(192, 1, 694),
    Range::new(193, 1, 430),
    Range::new(194, 1, 341),
    Range::new(195, 1, 410),
    Range::new(196, 1, 617),
    Range::new(197, 1, 624),
    Range::new(198, 1, 739),
    Range::new(199, 34, -43),
    Range::new(233, 30, -44),
    Range::new(263, 1, -46),
    Range::new(264, 14, -45),
    Range::new(278, 1, -47),
    Range::new(279, 12, -46),
    Range::new(291, 1, -50),
    Range::new(292, 10, -47),
    Range::new(302, 1, -49),
    Range::new(303, 15, -48),
    Range::new(318, 1, -50),
    Range::new(319, 55, -49),
    Range::new(374, 1, -51),
    Range::new(375, 72, -50),
    Range::new(447, 25, -51),
    Range::new(472, 32, -52),
    Range::new(504, 1, -54),
    Range::new(505, 69, -53),
    Range::new(574, 1, -55),
    Range::new(575, 87, -54),
    Range::new(662, 1, -56),
    Range::new(663, 3, -55),
    Range::new(666, 11, -54),
    Range::new(677, 1, -53),
    Range::new(678, 1, -67),
    Range::new(679, 11, -54),
    Range::new(690, 1, -56),
    Range::new(691, 9, -55),
    Range::new(700, 1, -57),
    Range::new(701, 9, -56),
    Range::new(710, 1, -58),
    Range::new(711, 5, -57),
    Range::new(716, 1, -93),
    Range::new(717, 67, -58),
    Range::new(784, 1, 21),
    Range::new(785, 1, -269),
    Range::new(786, 1, -126),
    Range::new(787, 1, -256),
    Range::new(788, 1, -266),
    Range::new(789, 1, 12),
    Range::new(790, 1, -273),
    Range::new(791, 1, 338),
    Range::new(792, 1, 11),
    Range::new(793, 1, 103),
    Range::new(794, 1, -134),
    Range::new(795, 1, -263),
    Range::new(796, 1, -278),
    Range::new(797, 1, 2),
    Range::new(798, 1, 10),
    Range::new(799, 1, 137),
    Range::new(800, 1, 18),
    Range::new(801, 1, -198),
    Range::new(802, 1, -179),
    Range::new(803, 1, -269),
    Range::new(804, 1, -195),
    Range::new(805, 1, 10),
    Range::new(806, 1, -202),
    Range::new(807, 1, 323),
    Range::new(808, 1, -198),
    Range::new(809, 1, 77),
    Range::new(810, 1, -187),
    Range::new(811, 1, -276),
    Range::new(812, 1, -207),
    Range::new(813, 1, 0),
    Range::new(814, 1, 7),
    Range::new(815, 1, 122),
    Range::new(816, 272, -90),
    Range::new(1088, 1, -374),
    Range::new(1089, 1, 58),
    Range::new(1090, 1, -478),
    Range::new(1091, 1, -694),
    Range::new(1092, 1, -258),
    Range::new(1093, 1, -468),
    Range::new(1094, 1, -277),
    Range::new(1095, 1, -291),
    Range::new(1096, 1, -262),
    Range::new(1097, 1, -436),
    Range::new(1098, 1, -282),
    Range::new(1099, 1, -297),
    Range::new(1100, 1, -265),
    Range::new(1101, 1, -994),
    Range::new(1102, 1, -378),
    Range::new(1103, 1, -487),
    Range::new(1104, 1, -734),
    Range::new(1105, 1, -281),
    Range::new(1106, 1, -608),
    Range::new(1107, 1, -729),
    Range::new(1108, 1, -731),
    Range::new(1109, 1, -730),
    Range::new(1110, 1, -934),
    Range::new(1111, 1, -495),
    Range::new(1112, 1, -742),
    Range::new(1113, 1, -289),
    Range::new(1114, 1, -734),
    Range::new(1115, 13, -117),
    Range::new(1128, 1, -95),
    Range::new(1129, 1, -94),
    Range::new(1130, 1, -96),
    Range::new(1131, 1, -95),
    Range::new(1132, 2, -121),
    Range::new(1134, 1, -118),
    Range::new(1135, 1, -120),
    Range::new(1136, 1, -122),
    Range::new(1137, 1, -124),
    Range::new(1138, 1, -98),
    Range::new(1139, 1, -100),
    Range::new(1140, 1, -102),
    Range::new(1141, 1, -104),
    Range::new(1142, 1, -122),
    Range::new(1143, 1, -124),
    Range::new(1144, 1, -126),
    Range::new(1145, 1, -128),
    Range::new(1146, 1, -122),
    Range::new(1147, 1, -124),
    Range::new(1148, 1, -126),
    Range::new(1149, 1, -128),
    Range::new(1150, 1, -122),
    Range::new(1151, 1, -124),
    Range::new(1152, 1, -126),
    Range::new(1153, 1, -128),
    Range::new(1154, 1, -110),
    Range::new(1155, 1, -112),
    Range::new(1156, 1, -114),
    Range::new(1157, 1, -116),
    Range::new(1158, 1, -126),
    Range::new(1159, 1, -128),
    Range::new(1160, 1, -130),
    Range::new(1161, 1, -132),
    Range::new(1162, 1, -114),
    Range::new(1163, 1, -116),
    Range::new(1164, 1, -118),
    Range::new(1165, 1, -120),
    Range::new(1166, 2, -117),
    Range::new(1168, 1, -116),
    Range::new(1169, 1, -118),
    Range::new(1170, 2, -117),
    Range::new(1172, 1, -116),
    Range::new(1173, 1, -118),
    Range::new(1174, 2, -117),
    Range::new(1176, 1, -116),
    Range::new(1177, 1, -118),
    Range::new(1178, 2, -117),
    Range::new(1180, 1, -116),
    Range::new(1181, 1, -118),
    Range::new(1182, 40, -117),
    Range::new(1222, 1, -116),
    Range::new(1223, 1, -118),
    Range::new(1224, 1, -119),
    Range::new(1225, 61, -118),
];

const V26_1_BLOCK_TO_REFERENCE: &[Range] = &[
    Range::new(0, 23, 0),
    Range::new(23, 11, 1),
    Range::new(34, 24, 2),
    Range::new(58, 12, 3),
    Range::new(70, 9, 4),
    Range::new(79, 9, 5),
    Range::new(88, 9, 6),
    Range::new(97, 29, 9),
    Range::new(126, 8, 10),
    Range::new(134, 22, 11),
    Range::new(156, 34, 43),
    Range::new(190, 29, 44),
    Range::new(219, 14, 45),
    Range::new(233, 12, 46),
    Range::new(245, 10, 47),
    Range::new(255, 15, 48),
    Range::new(270, 55, 49),
    Range::new(325, 72, 50),
    Range::new(397, 24, 51),
    Range::new(421, 31, 52),
    Range::new(452, 69, 53),
    Range::new(521, 87, 54),
    Range::new(608, 3, 55),
    Range::new(611, 1, 67),
    Range::new(612, 11, 54),
    Range::new(623, 1, 93),
    Range::new(624, 1, 53),
    Range::new(625, 11, 54),
    Range::new(636, 9, 55),
    Range::new(645, 9, 56),
    Range::new(654, 5, 57),
    Range::new(659, 67, 58),
    Range::new(726, 272, 90),
    Range::new(998, 13, 117),
    Range::new(1011, 2, 121),
    Range::new(1013, 1, 124),
    Range::new(1014, 1, 122),
    Range::new(1015, 1, 120),
    Range::new(1016, 1, 118),
    Range::new(1017, 1, 128),
    Range::new(1018, 1, 126),
    Range::new(1019, 1, 124),
    Range::new(1020, 1, 122),
    Range::new(1021, 1, 128),
    Range::new(1022, 1, 126),
    Range::new(1023, 1, 124),
    Range::new(1024, 1, 122),
    Range::new(1025, 1, 128),
    Range::new(1026, 1, 126),
    Range::new(1027, 1, 124),
    Range::new(1028, 1, 122),
    Range::new(1029, 1, 132),
    Range::new(1030, 1, 130),
    Range::new(1031, 1, 128),
    Range::new(1032, 1, 126),
    Range::new(1033, 1, 95),
    Range::new(1034, 1, 96),
    Range::new(1035, 1, 94),
    Range::new(1036, 1, 95),
    Range::new(1037, 1, 104),
    Range::new(1038, 1, 102),
    Range::new(1039, 1, 100),
    Range::new(1040, 1, 98),
    Range::new(1041, 1, 116),
    Range::new(1042, 1, 114),
    Range::new(1043, 1, 112),
    Range::new(1044, 1, 110),
    Range::new(1045, 1, 120),
    Range::new(1046, 1, 118),
    Range::new(1047, 1, 116),
    Range::new(1048, 1, 114),
    Range::new(1049, 2, 117),
    Range::new(1051, 1, 118),
    Range::new(1052, 1, 116),
    Range::new(1053, 2, 117),
    Range::new(1055, 1, 118),
    Range::new(1056, 1, 116),
    Range::new(1057, 2, 117),
    Range::new(1059, 1, 118),
    Range::new(1060, 1, 116),
    Range::new(1061, 2, 117),
    Range::new(1063, 1, 118),
    Range::new(1064, 1, 116),
    Range::new(1065, 40, 117),
    Range::new(1105, 1, 118),
    Range::new(1106, 1, 116),
    Range::new(1107, 61, 118),
];

const V26_1_BLOCK_ENTITY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 25, 0), Range::new(25, 23, 1)];

const V26_1_BLOCK_ENTITY_TYPE_TO_REFERENCE: &[Range] =
    &[Range::new(0, 25, 0), Range::new(26, 23, -1)];

const V26_1_CONSUME_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_CONSUME_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_CREATIVE_MODE_TAB_TO_CLIENT: &[Range] = &[Range::new(0, 14, 0)];

const V26_1_CREATIVE_MODE_TAB_TO_REFERENCE: &[Range] = &[Range::new(0, 14, 0)];

const V26_1_CUSTOM_STAT_TO_CLIENT: &[Range] = &[Range::new(0, 61, 0), Range::new(62, 16, -1)];

const V26_1_CUSTOM_STAT_TO_REFERENCE: &[Range] = &[Range::new(0, 61, 0), Range::new(61, 16, 1)];

const V26_1_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_1_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_1_DATA_COMPONENT_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 41, 0),
    Range::new(42, 1, -1),
    Range::new(45, 3, -3),
    Range::new(48, 32, -2),
    Range::new(81, 3, -3),
    Range::new(88, 29, -7),
];

const V26_1_DATA_COMPONENT_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 41, 0),
    Range::new(41, 1, 1),
    Range::new(42, 3, 3),
    Range::new(46, 32, 2),
    Range::new(78, 3, 3),
    Range::new(81, 29, 7),
];

const V26_1_DEBUG_SUBSCRIPTION_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_1_DEBUG_SUBSCRIPTION_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_1_DIALOG_ACTION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_1_DIALOG_ACTION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_1_DIALOG_BODY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_DIALOG_BODY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_DIALOG_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_DIALOG_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 31, 0)];

const V26_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 31, 0)];

const V26_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_1_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_ENTITY_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 33, 0),
    Range::new(33, 1, 36),
    Range::new(34, 72, -1),
    Range::new(106, 2, -12),
    Range::new(108, 25, -3),
    Range::new(133, 1, -16),
    Range::new(134, 27, -4),
];

const V26_1_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 33, 0),
    Range::new(33, 72, 1),
    Range::new(105, 25, 3),
    Range::new(130, 27, 4),
];

const V26_1_FLOAT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_1_FLOAT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_1_FLUID_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_FLUID_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_GAME_EVENT_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0), Range::new(10, 51, -1)];

const V26_1_GAME_EVENT_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0), Range::new(9, 51, 1)];

const V26_1_GAME_RULE_TO_CLIENT: &[Range] = &[Range::new(0, 59, 0)];

const V26_1_GAME_RULE_TO_REFERENCE: &[Range] = &[Range::new(0, 59, 0)];

const V26_1_HEIGHT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_HEIGHT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_INCOMING_RPC_METHODS_TO_CLIENT: &[Range] = &[Range::new(0, 69, 0)];

const V26_1_INCOMING_RPC_METHODS_TO_REFERENCE: &[Range] = &[Range::new(0, 69, 0)];

const V26_1_INPUT_CONTROL_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_1_INPUT_CONTROL_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_1_ITEM_TO_CLIENT: &[Range] = &[
    Range::new(0, 26, 0),
    Range::new(26, 1, 593),
    Range::new(27, 1, 59),
    Range::new(28, 1, 258),
    Range::new(29, 1, 410),
    Range::new(30, 1, 439),
    Range::new(31, 1, 272),
    Range::new(32, 1, 674),
    Range::new(33, 1, 656),
    Range::new(34, 1, 435),
    Range::new(35, 1, 402),
    Range::new(36, 1, 669),
    Range::new(37, 1, 650),
    Range::new(38, 1, 432),
    Range::new(39, 1, 160),
    Range::new(40, 1, 589),
    Range::new(41, 1, 249),
    Range::new(42, 1, 378),
    Range::new(43, 1, 416),
    Range::new(44, 1, 457),
    Range::new(45, 1, 372),
    Range::new(46, 1, 370),
    Range::new(47, 1, 371),
    Range::new(48, 1, 257),
    Range::new(49, 1, 241),
    Range::new(50, 1, 370),
    Range::new(51, 1, 408),
    Range::new(52, 1, 367),
    Range::new(53, 19, -27),
    Range::new(72, 1, -29),
    Range::new(73, 13, -28),
    Range::new(86, 1, -30),
    Range::new(87, 34, -29),
    Range::new(121, 3, -26),
    Range::new(124, 4, -10),
    Range::new(128, 3, -36),
    Range::new(131, 4, -33),
    Range::new(135, 4, -17),
    Range::new(139, 4, -37),
    Range::new(143, 4, -21),
    Range::new(147, 4, -41),
    Range::new(151, 4, -25),
    Range::new(155, 4, -45),
    Range::new(159, 13, -29),
    Range::new(172, 1, -32),
    Range::new(173, 14, -30),
    Range::new(187, 1, -32),
    Range::new(188, 11, -31),
    Range::new(199, 1, -33),
    Range::new(200, 12, -32),
    Range::new(212, 1, -35),
    Range::new(213, 11, -33),
    Range::new(224, 1, -37),
    Range::new(225, 1, -38),
    Range::new(226, 1, -42),
    Range::new(227, 14, -36),
    Range::new(241, 1, 11),
    Range::new(242, 24, -37),
    Range::new(266, 1, 424),
    Range::new(267, 1, 179),
    Range::new(268, 1, 61),
    Range::new(269, 1, 298),
    Range::new(270, 1, 182),
    Range::new(271, 1, 415),
    Range::new(272, 1, 175),
    Range::new(273, 1, 424),
    Range::new(274, 1, 414),
    Range::new(275, 1, 179),
    Range::new(276, 1, 53),
    Range::new(277, 1, 291),
    Range::new(278, 1, 170),
    Range::new(279, 1, 405),
    Range::new(280, 1, 413),
    Range::new(281, 1, 1111),
    Range::new(282, 1, 425),
    Range::new(283, 1, -8),
    Range::new(284, 1, 13),
    Range::new(285, 1, 14),
    Range::new(286, 1, -5),
    Range::new(287, 1, 417),
    Range::new(288, 1, -12),
    Range::new(289, 1, 425),
    Range::new(290, 1, -6),
    Range::new(291, 1, -8),
    Range::new(292, 1, 5),
    Range::new(293, 1, 7),
    Range::new(294, 1, -17),
    Range::new(295, 1, 407),
    Range::new(296, 1, 414),
    Range::new(297, 1, 1094),
    Range::new(298, 21, -69),
    Range::new(319, 1, 747),
    Range::new(320, 30, -70),
    Range::new(350, 1, -72),
    Range::new(351, 34, -71),
    Range::new(385, 1, -70),
    Range::new(386, 40, -72),
    Range::new(426, 1, -74),
    Range::new(427, 97, -73),
    Range::new(524, 1, -75),
    Range::new(525, 180, -74),
    Range::new(705, 1, -15),
    Range::new(706, 1, -260),
    Range::new(707, 1, -378),
    Range::new(708, 1, -141),
    Range::new(709, 1, -257),
    Range::new(710, 1, -24),
    Range::new(711, 1, -264),
    Range::new(712, 1, -15),
    Range::new(713, 1, -25),
    Range::new(714, 1, -260),
    Range::new(715, 1, -386),
    Range::new(716, 1, -148),
    Range::new(717, 1, -269),
    Range::new(718, 1, -34),
    Range::new(719, 1, -26),
    Range::new(720, 1, 672),
    Range::new(721, 1, -14),
    Range::new(722, 1, -447),
    Range::new(723, 1, -426),
    Range::new(724, 1, -425),
    Range::new(725, 1, -444),
    Range::new(726, 1, -22),
    Range::new(727, 1, -451),
    Range::new(728, 1, -14),
    Range::new(729, 1, -445),
    Range::new(730, 1, -447),
    Range::new(731, 1, -434),
    Range::new(732, 1, -432),
    Range::new(733, 1, -456),
    Range::new(734, 1, -32),
    Range::new(735, 1, -25),
    Range::new(736, 1, 655),
    Range::new(737, 130, -106),
    Range::new(867, 1, -108),
    Range::new(868, 16, -107),
    Range::new(884, 1, -109),
    Range::new(885, 13, -108),
    Range::new(898, 1, -110),
    Range::new(899, 21, -109),
    Range::new(920, 1, -111),
    Range::new(921, 20, -110),
    Range::new(941, 1, -112),
    Range::new(942, 51, -111),
    Range::new(993, 2, -115),
    Range::new(995, 116, -113),
    Range::new(1111, 1, -115),
    Range::new(1112, 12, -114),
    Range::new(1124, 1, -116),
    Range::new(1125, 15, -115),
    Range::new(1140, 30, -116),
    Range::new(1170, 16, -664),
    Range::new(1186, 49, -132),
    Range::new(1235, 1, -144),
    Range::new(1236, 3, -133),
    Range::new(1239, 1, -134),
    Range::new(1240, 1, -135),
    Range::new(1241, 1, -136),
    Range::new(1242, 1, -137),
    Range::new(1243, 1, -138),
    Range::new(1244, 1, -139),
    Range::new(1245, 1, -140),
    Range::new(1246, 1, -141),
    Range::new(1247, 1, -142),
    Range::new(1248, 1, -143),
    Range::new(1249, 1, -144),
    Range::new(1250, 1, -145),
    Range::new(1251, 1, -146),
    Range::new(1252, 1, -147),
    Range::new(1253, 1, -148),
    Range::new(1254, 62, -149),
    Range::new(1316, 1, -120),
    Range::new(1317, 147, -150),
    Range::new(1464, 108, -151),
    Range::new(1572, 86, -152),
];

const V26_1_ITEM_TO_REFERENCE: &[Range] = &[
    Range::new(0, 26, 0),
    Range::new(26, 19, 27),
    Range::new(45, 13, 28),
    Range::new(58, 34, 29),
    Range::new(92, 3, 36),
    Range::new(95, 3, 26),
    Range::new(98, 4, 33),
    Range::new(102, 4, 37),
    Range::new(106, 4, 41),
    Range::new(110, 4, 45),
    Range::new(114, 4, 10),
    Range::new(118, 4, 17),
    Range::new(122, 4, 21),
    Range::new(126, 4, 25),
    Range::new(130, 13, 29),
    Range::new(143, 14, 30),
    Range::new(157, 11, 31),
    Range::new(168, 12, 32),
    Range::new(180, 11, 33),
    Range::new(191, 14, 36),
    Range::new(205, 24, 37),
    Range::new(229, 21, 69),
    Range::new(250, 30, 70),
    Range::new(280, 34, 71),
    Range::new(314, 40, 72),
    Range::new(354, 97, 73),
    Range::new(451, 180, 74),
    Range::new(631, 130, 106),
    Range::new(761, 16, 107),
    Range::new(777, 13, 108),
    Range::new(790, 21, 109),
    Range::new(811, 20, 110),
    Range::new(831, 51, 111),
    Range::new(882, 116, 113),
    Range::new(998, 12, 114),
    Range::new(1010, 15, 115),
    Range::new(1025, 29, 116),
    Range::new(1054, 49, 132),
    Range::new(1103, 3, 133),
    Range::new(1106, 61, 149),
    Range::new(1167, 146, 150),
    Range::new(1313, 108, 151),
    Range::new(1421, 85, 152),
];

const V26_1_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_LOOT_POOL_ENTRY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_1_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_1_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_MAP_DECORATION_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 35, 0),
    Range::new(35, 1, -9),
    Range::new(36, 1, -2),
    Range::new(37, 1, -5),
    Range::new(38, 1, -12),
    Range::new(39, 1, -30),
];

const V26_1_MAP_DECORATION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 35, 0)];

const V26_1_MEMORY_MODULE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 43, 0), Range::new(43, 72, 1)];

const V26_1_MEMORY_MODULE_TYPE_TO_REFERENCE: &[Range] =
    &[Range::new(0, 43, 0), Range::new(44, 72, -1)];

const V26_1_MENU_TO_CLIENT: &[Range] = &[Range::new(0, 25, 0)];

const V26_1_MENU_TO_REFERENCE: &[Range] = &[Range::new(0, 25, 0)];

const V26_1_MOB_EFFECT_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_1_MOB_EFFECT_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_1_NUMBER_FORMAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_NUMBER_FORMAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_PARTICLE_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 4, 0),
    Range::new(4, 1, -1),
    Range::new(5, 1, 58),
    Range::new(6, 1, -2),
    Range::new(11, 32, -7),
    Range::new(43, 1, -9),
    Range::new(44, 1, -10),
    Range::new(45, 1, -11),
    Range::new(46, 81, -10),
    Range::new(127, 1, -75),
];

const V26_1_PARTICLE_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 4, 0),
    Range::new(4, 32, 7),
    Range::new(36, 81, 10),
];

const V26_1_PERMISSION_CHECK_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_PERMISSION_CHECK_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_PERMISSION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_PERMISSION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_POINT_OF_INTEREST_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 21, 0)];

const V26_1_POINT_OF_INTEREST_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 21, 0)];

const V26_1_POS_RULE_TEST_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_POS_RULE_TEST_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_POSITION_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_POSITION_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_POTION_TO_CLIENT: &[Range] = &[Range::new(0, 46, 0)];

const V26_1_POTION_TO_REFERENCE: &[Range] = &[Range::new(0, 46, 0)];

const V26_1_RECIPE_BOOK_CATEGORY_TO_CLIENT: &[Range] = &[Range::new(0, 13, 0)];

const V26_1_RECIPE_BOOK_CATEGORY_TO_REFERENCE: &[Range] = &[Range::new(0, 13, 0)];

const V26_1_RECIPE_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_RECIPE_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_1_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_1_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_1_SENSOR_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 24, 0)];

const V26_1_SENSOR_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 24, 0)];

const V26_1_SLOT_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 11, 0)];

const V26_1_SLOT_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 11, 0)];

const V26_1_SLOT_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_SLOT_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_1_SOUND_EVENT_TO_CLIENT: &[Range] = &[
    Range::new(0, 228, 0),
    Range::new(229, 6, -1),
    Range::new(236, 256, -2),
    Range::new(496, 541, -6),
    Range::new(1038, 45, -7),
    Range::new(1084, 529, -8),
    Range::new(1619, 297, -14),
];

const V26_1_SOUND_EVENT_TO_REFERENCE: &[Range] = &[
    Range::new(0, 228, 0),
    Range::new(228, 6, 1),
    Range::new(234, 256, 2),
    Range::new(490, 541, 6),
    Range::new(1031, 45, 7),
    Range::new(1076, 529, 8),
    Range::new(1605, 297, 14),
];

const V26_1_SPAWN_CONDITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_SPAWN_CONDITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_1_STAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_1_STAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_1_TEST_FUNCTION_TO_CLIENT: &[Range] = &[Range::new(0, 1, 0)];

const V26_1_TEST_FUNCTION_TO_REFERENCE: &[Range] = &[Range::new(0, 1, 0)];

const V26_1_TEST_INSTANCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_TEST_INSTANCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_1_TRIGGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 58, 0)];

const V26_1_TRIGGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 58, 0)];

const V26_1_VILLAGER_PROFESSION_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_1_VILLAGER_PROFESSION_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_1_VILLAGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_1_VILLAGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

static V26_1: Tables = Tables {
    registries: [
        Some(RegistryTables {
            to_client: V26_1_ACTIVITY_TO_CLIENT,
            to_reference: V26_1_ACTIVITY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ATTRIBUTE_TO_CLIENT,
            to_reference: V26_1_ATTRIBUTE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_BLOCK_TO_CLIENT,
            to_reference: V26_1_BLOCK_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_BLOCK_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_1_BLOCK_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        Some(RegistryTables {
            to_client: V26_1_CONSUME_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_1_CONSUME_EFFECT_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        Some(RegistryTables {
            to_client: V26_1_CREATIVE_MODE_TAB_TO_CLIENT,
            to_reference: V26_1_CREATIVE_MODE_TAB_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_CUSTOM_STAT_TO_CLIENT,
            to_reference: V26_1_CUSTOM_STAT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_1_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_DATA_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_1_DATA_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_DEBUG_SUBSCRIPTION_TO_CLIENT,
            to_reference: V26_1_DEBUG_SUBSCRIPTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_DIALOG_ACTION_TYPE_TO_CLIENT,
            to_reference: V26_1_DIALOG_ACTION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_DIALOG_BODY_TYPE_TO_CLIENT,
            to_reference: V26_1_DIALOG_BODY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_DIALOG_TYPE_TO_CLIENT,
            to_reference: V26_1_DIALOG_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT,
            to_reference: V26_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_1_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_1_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_FLOAT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_1_FLOAT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_FLUID_TO_CLIENT,
            to_reference: V26_1_FLUID_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_GAME_EVENT_TO_CLIENT,
            to_reference: V26_1_GAME_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_GAME_RULE_TO_CLIENT,
            to_reference: V26_1_GAME_RULE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_HEIGHT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_1_HEIGHT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_INCOMING_RPC_METHODS_TO_CLIENT,
            to_reference: V26_1_INCOMING_RPC_METHODS_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_INPUT_CONTROL_TYPE_TO_CLIENT,
            to_reference: V26_1_INPUT_CONTROL_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_ITEM_TO_CLIENT,
            to_reference: V26_1_ITEM_TO_REFERENCE,
        }),
        None,
        None,
        Some(RegistryTables {
            to_client: V26_1_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_1_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_LOOT_POOL_ENTRY_TYPE_TO_CLIENT,
            to_reference: V26_1_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_1_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_MAP_DECORATION_TYPE_TO_CLIENT,
            to_reference: V26_1_MAP_DECORATION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_MEMORY_MODULE_TYPE_TO_CLIENT,
            to_reference: V26_1_MEMORY_MODULE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_MENU_TO_CLIENT,
            to_reference: V26_1_MENU_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_MOB_EFFECT_TO_CLIENT,
            to_reference: V26_1_MOB_EFFECT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_NUMBER_FORMAT_TYPE_TO_CLIENT,
            to_reference: V26_1_NUMBER_FORMAT_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_PARTICLE_TYPE_TO_CLIENT,
            to_reference: V26_1_PARTICLE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_PERMISSION_CHECK_TYPE_TO_CLIENT,
            to_reference: V26_1_PERMISSION_CHECK_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_PERMISSION_TYPE_TO_CLIENT,
            to_reference: V26_1_PERMISSION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_POINT_OF_INTEREST_TYPE_TO_CLIENT,
            to_reference: V26_1_POINT_OF_INTEREST_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_POS_RULE_TEST_TO_CLIENT,
            to_reference: V26_1_POS_RULE_TEST_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_POSITION_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_1_POSITION_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_POTION_TO_CLIENT,
            to_reference: V26_1_POTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_RECIPE_BOOK_CATEGORY_TO_CLIENT,
            to_reference: V26_1_RECIPE_BOOK_CATEGORY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_RECIPE_DISPLAY_TO_CLIENT,
            to_reference: V26_1_RECIPE_DISPLAY_TO_REFERENCE,
        }),
        None,
        None,
        Some(RegistryTables {
            to_client: V26_1_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT,
            to_reference: V26_1_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_SENSOR_TYPE_TO_CLIENT,
            to_reference: V26_1_SENSOR_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_SLOT_DISPLAY_TO_CLIENT,
            to_reference: V26_1_SLOT_DISPLAY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_SLOT_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_1_SLOT_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_SOUND_EVENT_TO_CLIENT,
            to_reference: V26_1_SOUND_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_SPAWN_CONDITION_TYPE_TO_CLIENT,
            to_reference: V26_1_SPAWN_CONDITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_STAT_TYPE_TO_CLIENT,
            to_reference: V26_1_STAT_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_TEST_FUNCTION_TO_CLIENT,
            to_reference: V26_1_TEST_FUNCTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_TEST_INSTANCE_TYPE_TO_CLIENT,
            to_reference: V26_1_TEST_INSTANCE_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_1_TRIGGER_TYPE_TO_CLIENT,
            to_reference: V26_1_TRIGGER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_VILLAGER_PROFESSION_TO_CLIENT,
            to_reference: V26_1_VILLAGER_PROFESSION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_1_VILLAGER_TYPE_TO_CLIENT,
            to_reference: V26_1_VILLAGER_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ],
    block_states: V26_1_BLOCK_STATES,
    block_state_count: 29873,
};

const V26_2_BLOCK_STATES: &[Range] = &[
    Range::new(0, 27, 0),
    Range::new(27, 1, -2),
    Range::new(28, 58, -1),
    Range::new(86, 2, -43),
    Range::new(88, 78, -3),
    Range::new(166, 3, -9),
    Range::new(169, 35, -6),
    Range::new(204, 3, -15),
    Range::new(207, 27, -9),
    Range::new(234, 3, -212),
    Range::new(237, 27, -12),
    Range::new(264, 3, -18),
    Range::new(267, 252, -15),
    Range::new(519, 28, -127),
    Range::new(547, 28, -155),
    Range::new(575, 28, -267),
    Range::new(603, 1683, -99),
    Range::new(2286, 16, -291),
    Range::new(2302, 65, -115),
    Range::new(2367, 1, 18664),
    Range::new(2368, 57, -116),
    Range::new(2425, 80, 13511),
    Range::new(2505, 80, 9467),
    Range::new(2585, 80, 12131),
    Range::new(2665, 80, 10049),
    Range::new(2745, 80, 9707),
    Range::new(2825, 80, 12791),
    Range::new(2905, 80, 9147),
    Range::new(2985, 80, 27846),
    Range::new(3065, 80, 12711),
    Range::new(3145, 80, 18241),
    Range::new(3225, 80, 11491),
    Range::new(3305, 80, 9489),
    Range::new(3385, 80, 8747),
    Range::new(3465, 80, 11991),
    Range::new(3545, 80, 12631),
    Range::new(3625, 80, 19032),
    Range::new(3705, 6, 12753),
    Range::new(3711, 6, 9643),
    Range::new(3717, 6, 9757),
    Range::new(3723, 6, 9157),
    Range::new(3729, 6, 9661),
    Range::new(3735, 6, 12705),
    Range::new(3741, 6, 9619),
    Range::new(3747, 6, 27164),
    Range::new(3753, 6, 9643),
    Range::new(3759, 6, 17281),
    Range::new(3765, 6, 9709),
    Range::new(3771, 6, 9115),
    Range::new(3777, 6, 9589),
    Range::new(3783, 6, 12645),
    Range::new(3789, 6, 12687),
    Range::new(3795, 6, 18942),
    Range::new(3801, 931, -1492),
    Range::new(4732, 2447, -1556),
    Range::new(7179, 32, -1620),
    Range::new(7211, 276, -1588),
    Range::new(7487, 8, -1604),
    Range::new(7495, 712, -1596),
    Range::new(8207, 64, -1852),
    Range::new(8271, 136, -1660),
    Range::new(8407, 8, -1676),
    Range::new(8415, 132, -1668),
    Range::new(8547, 2, -1672),
    Range::new(8549, 811, -1670),
    Range::new(9360, 64, -1798),
    Range::new(9424, 1803, -1734),
    Range::new(11227, 1, -1741),
    Range::new(11228, 1, -1743),
    Range::new(11229, 1, -1741),
    Range::new(11230, 1, -1743),
    Range::new(11231, 1, -1741),
    Range::new(11232, 1, -1743),
    Range::new(11233, 1, -1741),
    Range::new(11234, 1, -1743),
    Range::new(11235, 1146, -1742),
    Range::new(12381, 253, -1743),
    Range::new(12634, 24, -1791),
    Range::new(12658, 1481, -1767),
    Range::new(14139, 80, -1927),
    Range::new(14219, 1012, -1847),
    Range::new(15231, 6, -1859),
    Range::new(15237, 18, -1853),
    Range::new(15255, 66, -1847),
    Range::new(15321, 1, -1841),
    Range::new(15322, 6, -1920),
    Range::new(15328, 259, -1847),
    Range::new(15587, 32, -1911),
    Range::new(15619, 288, -1879),
    Range::new(15907, 32, -1943),
    Range::new(15939, 544, -1911),
    Range::new(16483, 64, -2039),
    Range::new(16547, 141, -1975),
    Range::new(16688, 6, -3214),
    Range::new(16694, 333, -1981),
    Range::new(17027, 80, -1091),
    Range::new(17107, 80, -5135),
    Range::new(17187, 80, -2471),
    Range::new(17267, 80, -4553),
    Range::new(17347, 80, -4895),
    Range::new(17427, 80, -1811),
    Range::new(17507, 80, -5455),
    Range::new(17587, 80, 13244),
    Range::new(17667, 80, -1891),
    Range::new(17747, 80, 3639),
    Range::new(17827, 80, -3111),
    Range::new(17907, 80, -5113),
    Range::new(17987, 80, -5855),
    Range::new(18067, 80, -2611),
    Range::new(18147, 80, -1971),
    Range::new(18227, 80, 4430),
    Range::new(18307, 6, -1849),
    Range::new(18313, 6, -4959),
    Range::new(18319, 6, -4845),
    Range::new(18325, 6, -5445),
    Range::new(18331, 6, -4941),
    Range::new(18337, 6, -1897),
    Range::new(18343, 6, -4983),
    Range::new(18349, 6, 12562),
    Range::new(18355, 6, -4959),
    Range::new(18361, 6, 2679),
    Range::new(18367, 6, -4893),
    Range::new(18373, 6, -5487),
    Range::new(18379, 6, -5013),
    Range::new(18385, 6, -1957),
    Range::new(18391, 6, -1915),
    Range::new(18397, 6, 4340),
    Range::new(18403, 17320, -3357),
];

const V26_2_ACTIVITY_TO_CLIENT: &[Range] = &[Range::new(0, 26, 0)];

const V26_2_ACTIVITY_TO_REFERENCE: &[Range] = &[Range::new(0, 26, 0)];

const V26_2_ATTRIBUTE_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_2_ATTRIBUTE_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_2_BLOCK_TO_CLIENT: &[Range] = &[
    Range::new(0, 23, 0),
    Range::new(23, 1, -2),
    Range::new(24, 11, -1),
    Range::new(35, 1, -3),
    Range::new(36, 24, -2),
    Range::new(60, 1, -4),
    Range::new(61, 12, -3),
    Range::new(73, 1, -6),
    Range::new(74, 9, -4),
    Range::new(83, 1, -63),
    Range::new(84, 9, -5),
    Range::new(93, 1, -7),
    Range::new(94, 9, -6),
    Range::new(103, 1, -10),
    Range::new(104, 1, -11),
    Range::new(105, 1, -15),
    Range::new(106, 29, -9),
    Range::new(135, 1, -21),
    Range::new(136, 8, -10),
    Range::new(144, 1, 738),
    Range::new(145, 22, -11),
    Range::new(167, 1, 638),
    Range::new(168, 1, 348),
    Range::new(169, 1, 491),
    Range::new(170, 1, 361),
    Range::new(171, 1, 351),
    Range::new(172, 1, 629),
    Range::new(173, 1, 344),
    Range::new(174, 1, 983),
    Range::new(175, 1, 628),
    Range::new(176, 1, 720),
    Range::new(177, 1, 483),
    Range::new(178, 1, 354),
    Range::new(179, 1, 339),
    Range::new(180, 1, 619),
    Range::new(181, 1, 627),
    Range::new(182, 1, 754),
    Range::new(183, 1, 635),
    Range::new(184, 1, 419),
    Range::new(185, 1, 438),
    Range::new(186, 1, 348),
    Range::new(187, 1, 422),
    Range::new(188, 1, 627),
    Range::new(189, 1, 415),
    Range::new(190, 1, 968),
    Range::new(191, 1, 419),
    Range::new(192, 1, 694),
    Range::new(193, 1, 430),
    Range::new(194, 1, 341),
    Range::new(195, 1, 410),
    Range::new(196, 1, 617),
    Range::new(197, 1, 624),
    Range::new(198, 1, 739),
    Range::new(199, 34, -43),
    Range::new(233, 30, -44),
    Range::new(263, 1, -46),
    Range::new(264, 14, -45),
    Range::new(278, 1, -47),
    Range::new(279, 12, -46),
    Range::new(291, 1, -50),
    Range::new(292, 10, -47),
    Range::new(302, 1, -49),
    Range::new(303, 15, -48),
    Range::new(318, 1, -50),
    Range::new(319, 55, -49),
    Range::new(374, 1, -51),
    Range::new(375, 72, -50),
    Range::new(447, 25, -51),
    Range::new(472, 32, -52),
    Range::new(504, 1, -54),
    Range::new(505, 69, -53),
    Range::new(574, 1, -55),
    Range::new(575, 87, -54),
    Range::new(662, 1, -56),
    Range::new(663, 3, -55),
    Range::new(666, 11, -54),
    Range::new(677, 1, -53),
    Range::new(678, 1, -67),
    Range::new(679, 11, -54),
    Range::new(690, 1, -56),
    Range::new(691, 9, -55),
    Range::new(700, 1, -57),
    Range::new(701, 9, -56),
    Range::new(710, 1, -58),
    Range::new(711, 5, -57),
    Range::new(716, 1, -93),
    Range::new(717, 67, -58),
    Range::new(784, 1, 21),
    Range::new(785, 1, -269),
    Range::new(786, 1, -126),
    Range::new(787, 1, -256),
    Range::new(788, 1, -266),
    Range::new(789, 1, 12),
    Range::new(790, 1, -273),
    Range::new(791, 1, 366),
    Range::new(792, 1, 11),
    Range::new(793, 1, 103),
    Range::new(794, 1, -134),
    Range::new(795, 1, -263),
    Range::new(796, 1, -278),
    Range::new(797, 1, 2),
    Range::new(798, 1, 10),
    Range::new(799, 1, 137),
    Range::new(800, 1, 18),
    Range::new(801, 1, -198),
    Range::new(802, 1, -179),
    Range::new(803, 1, -269),
    Range::new(804, 1, -195),
    Range::new(805, 1, 10),
    Range::new(806, 1, -202),
    Range::new(807, 1, 351),
    Range::new(808, 1, -198),
    Range::new(809, 1, 77),
    Range::new(810, 1, -187),
    Range::new(811, 1, -276),
    Range::new(812, 1, -207),
    Range::new(813, 1, 0),
    Range::new(814, 1, 7),
    Range::new(815, 1, 122),
    Range::new(816, 470, -90),
];

const V26_2_BLOCK_TO_REFERENCE: &[Range] = &[
    Range::new(0, 23, 0),
    Range::new(23, 11, 1),
    Range::new(34, 24, 2),
    Range::new(58, 12, 3),
    Range::new(70, 9, 4),
    Range::new(79, 9, 5),
    Range::new(88, 9, 6),
    Range::new(97, 29, 9),
    Range::new(126, 8, 10),
    Range::new(134, 22, 11),
    Range::new(156, 34, 43),
    Range::new(190, 29, 44),
    Range::new(219, 14, 45),
    Range::new(233, 12, 46),
    Range::new(245, 10, 47),
    Range::new(255, 15, 48),
    Range::new(270, 55, 49),
    Range::new(325, 72, 50),
    Range::new(397, 24, 51),
    Range::new(421, 31, 52),
    Range::new(452, 69, 53),
    Range::new(521, 87, 54),
    Range::new(608, 3, 55),
    Range::new(611, 1, 67),
    Range::new(612, 11, 54),
    Range::new(623, 1, 93),
    Range::new(624, 1, 53),
    Range::new(625, 11, 54),
    Range::new(636, 9, 55),
    Range::new(645, 9, 56),
    Range::new(654, 5, 57),
    Range::new(659, 67, 58),
    Range::new(726, 470, 90),
];

const V26_2_BLOCK_ENTITY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 49, 0)];

const V26_2_BLOCK_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 49, 0)];

const V26_2_CONSUME_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_CONSUME_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_CREATIVE_MODE_TAB_TO_CLIENT: &[Range] = &[Range::new(0, 14, 0)];

const V26_2_CREATIVE_MODE_TAB_TO_REFERENCE: &[Range] = &[Range::new(0, 14, 0)];

const V26_2_CUSTOM_STAT_TO_CLIENT: &[Range] = &[Range::new(0, 61, 0), Range::new(62, 16, -1)];

const V26_2_CUSTOM_STAT_TO_REFERENCE: &[Range] = &[Range::new(0, 61, 0), Range::new(61, 16, 1)];

const V26_2_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_2_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_2_DATA_COMPONENT_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 41, 0),
    Range::new(42, 1, -1),
    Range::new(45, 3, -3),
    Range::new(48, 36, -2),
    Range::new(88, 29, -6),
];

const V26_2_DATA_COMPONENT_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 41, 0),
    Range::new(41, 1, 1),
    Range::new(42, 3, 3),
    Range::new(46, 36, 2),
    Range::new(82, 29, 6),
];

const V26_2_DEBUG_SUBSCRIPTION_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_2_DEBUG_SUBSCRIPTION_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_2_DIALOG_ACTION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_2_DIALOG_ACTION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_2_DIALOG_BODY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_DIALOG_BODY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_DIALOG_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_DIALOG_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 31, 0)];

const V26_2_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 31, 0)];

const V26_2_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_2_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_2_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_2_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_2_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_ENTITY_SUB_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 25, 0)];

const V26_2_ENTITY_SUB_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 25, 0)];

const V26_2_ENTITY_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 33, 0),
    Range::new(33, 1, 36),
    Range::new(34, 72, -1),
    Range::new(106, 2, -12),
    Range::new(108, 53, -3),
];

const V26_2_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 33, 0),
    Range::new(33, 72, 1),
    Range::new(105, 53, 3),
];

const V26_2_FLOAT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_2_FLOAT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_2_FLUID_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_FLUID_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_GAME_EVENT_TO_CLIENT: &[Range] = &[Range::new(0, 61, 0)];

const V26_2_GAME_EVENT_TO_REFERENCE: &[Range] = &[Range::new(0, 61, 0)];

const V26_2_GAME_RULE_TO_CLIENT: &[Range] = &[Range::new(0, 59, 0)];

const V26_2_GAME_RULE_TO_REFERENCE: &[Range] = &[Range::new(0, 59, 0)];

const V26_2_HEIGHT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_HEIGHT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_INCOMING_RPC_METHODS_TO_CLIENT: &[Range] = &[Range::new(0, 69, 0)];

const V26_2_INCOMING_RPC_METHODS_TO_REFERENCE: &[Range] = &[Range::new(0, 69, 0)];

const V26_2_INPUT_CONTROL_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_2_INPUT_CONTROL_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_2_ITEM_TO_CLIENT: &[Range] = &[
    Range::new(0, 72, 0),
    Range::new(72, 1, -2),
    Range::new(73, 13, -1),
    Range::new(86, 1, -3),
    Range::new(87, 85, -2),
    Range::new(172, 1, -5),
    Range::new(173, 14, -3),
    Range::new(187, 1, -5),
    Range::new(188, 11, -4),
    Range::new(199, 1, -6),
    Range::new(200, 12, -5),
    Range::new(212, 1, -8),
    Range::new(213, 11, -6),
    Range::new(224, 1, -10),
    Range::new(225, 1, -11),
    Range::new(226, 1, -15),
    Range::new(227, 14, -9),
    Range::new(241, 1, 38),
    Range::new(242, 24, -10),
    Range::new(266, 1, 451),
    Range::new(267, 1, 206),
    Range::new(268, 1, 88),
    Range::new(269, 1, 325),
    Range::new(270, 1, 209),
    Range::new(271, 1, 442),
    Range::new(272, 1, 202),
    Range::new(273, 1, 451),
    Range::new(274, 1, 441),
    Range::new(275, 1, 206),
    Range::new(276, 1, 80),
    Range::new(277, 1, 318),
    Range::new(278, 1, 197),
    Range::new(279, 1, 432),
    Range::new(280, 1, 440),
    Range::new(281, 1, 1141),
    Range::new(282, 1, 452),
    Range::new(283, 1, 19),
    Range::new(284, 1, 40),
    Range::new(285, 1, 41),
    Range::new(286, 1, 22),
    Range::new(287, 1, 444),
    Range::new(288, 1, 15),
    Range::new(289, 1, 452),
    Range::new(290, 1, 21),
    Range::new(291, 1, 19),
    Range::new(292, 1, 32),
    Range::new(293, 1, 34),
    Range::new(294, 1, 10),
    Range::new(295, 1, 434),
    Range::new(296, 1, 441),
    Range::new(297, 1, 1124),
    Range::new(298, 21, -42),
    Range::new(319, 1, 775),
    Range::new(320, 30, -43),
    Range::new(350, 1, -45),
    Range::new(351, 34, -44),
    Range::new(385, 1, -43),
    Range::new(386, 40, -45),
    Range::new(426, 1, -47),
    Range::new(427, 97, -46),
    Range::new(524, 1, -48),
    Range::new(525, 180, -47),
    Range::new(705, 1, 12),
    Range::new(706, 1, -233),
    Range::new(707, 1, -351),
    Range::new(708, 1, -114),
    Range::new(709, 1, -230),
    Range::new(710, 1, 3),
    Range::new(711, 1, -237),
    Range::new(712, 1, 12),
    Range::new(713, 1, 2),
    Range::new(714, 1, -233),
    Range::new(715, 1, -359),
    Range::new(716, 1, -121),
    Range::new(717, 1, -242),
    Range::new(718, 1, -7),
    Range::new(719, 1, 1),
    Range::new(720, 1, 702),
    Range::new(721, 1, 13),
    Range::new(722, 1, -420),
    Range::new(723, 1, -399),
    Range::new(724, 1, -398),
    Range::new(725, 1, -417),
    Range::new(726, 1, 5),
    Range::new(727, 1, -424),
    Range::new(728, 1, 13),
    Range::new(729, 1, -418),
    Range::new(730, 1, -420),
    Range::new(731, 1, -407),
    Range::new(732, 1, -405),
    Range::new(733, 1, -429),
    Range::new(734, 1, -5),
    Range::new(735, 1, 2),
    Range::new(736, 1, 685),
    Range::new(737, 130, -79),
    Range::new(867, 1, -81),
    Range::new(868, 16, -80),
    Range::new(884, 1, -82),
    Range::new(885, 13, -81),
    Range::new(898, 1, -83),
    Range::new(899, 21, -82),
    Range::new(920, 1, -84),
    Range::new(921, 20, -83),
    Range::new(941, 1, -85),
    Range::new(942, 51, -84),
    Range::new(993, 2, -88),
    Range::new(995, 116, -86),
    Range::new(1111, 1, -88),
    Range::new(1112, 12, -87),
    Range::new(1124, 1, -89),
    Range::new(1125, 45, -88),
    Range::new(1170, 16, -637),
    Range::new(1186, 49, -104),
    Range::new(1235, 1, -116),
    Range::new(1236, 3, -105),
    Range::new(1239, 1, -106),
    Range::new(1240, 1, -107),
    Range::new(1241, 1, -108),
    Range::new(1242, 1, -109),
    Range::new(1243, 1, -110),
    Range::new(1244, 1, -111),
    Range::new(1245, 1, -112),
    Range::new(1246, 1, -113),
    Range::new(1247, 1, -114),
    Range::new(1248, 1, -115),
    Range::new(1249, 1, -116),
    Range::new(1250, 1, -117),
    Range::new(1251, 1, -118),
    Range::new(1252, 1, -119),
    Range::new(1253, 1, -120),
    Range::new(1254, 404, -121),
];

const V26_2_ITEM_TO_REFERENCE: &[Range] = &[
    Range::new(0, 72, 0),
    Range::new(72, 13, 1),
    Range::new(85, 85, 2),
    Range::new(170, 14, 3),
    Range::new(184, 11, 4),
    Range::new(195, 12, 5),
    Range::new(207, 11, 6),
    Range::new(218, 14, 9),
    Range::new(232, 24, 10),
    Range::new(256, 21, 42),
    Range::new(277, 30, 43),
    Range::new(307, 34, 44),
    Range::new(341, 40, 45),
    Range::new(381, 97, 46),
    Range::new(478, 180, 47),
    Range::new(658, 130, 79),
    Range::new(788, 16, 80),
    Range::new(804, 13, 81),
    Range::new(817, 21, 82),
    Range::new(838, 20, 83),
    Range::new(858, 51, 84),
    Range::new(909, 116, 86),
    Range::new(1025, 12, 87),
    Range::new(1037, 45, 88),
    Range::new(1082, 49, 104),
    Range::new(1131, 3, 105),
    Range::new(1134, 403, 121),
];

const V26_2_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_LOOT_POOL_ENTRY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_2_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_2_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_MAP_DECORATION_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 35, 0),
    Range::new(35, 1, -9),
    Range::new(36, 1, -2),
    Range::new(37, 1, -5),
    Range::new(38, 1, -12),
    Range::new(39, 1, -30),
];

const V26_2_MAP_DECORATION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 35, 0)];

const V26_2_MEMORY_MODULE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 43, 0), Range::new(43, 72, 1)];

const V26_2_MEMORY_MODULE_TYPE_TO_REFERENCE: &[Range] =
    &[Range::new(0, 43, 0), Range::new(44, 72, -1)];

const V26_2_MENU_TO_CLIENT: &[Range] = &[Range::new(0, 25, 0)];

const V26_2_MENU_TO_REFERENCE: &[Range] = &[Range::new(0, 25, 0)];

const V26_2_MOB_EFFECT_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_2_MOB_EFFECT_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_2_NUMBER_FORMAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_NUMBER_FORMAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_PARTICLE_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 43, 0),
    Range::new(43, 1, -2),
    Range::new(44, 1, -3),
    Range::new(45, 1, -4),
    Range::new(46, 82, -3),
];

const V26_2_PARTICLE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 43, 0), Range::new(43, 82, 3)];

const V26_2_PERMISSION_CHECK_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_PERMISSION_CHECK_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_PERMISSION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_PERMISSION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_POINT_OF_INTEREST_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 21, 0)];

const V26_2_POINT_OF_INTEREST_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 21, 0)];

const V26_2_POS_RULE_TEST_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_POS_RULE_TEST_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_POSITION_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_POSITION_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_POTION_TO_CLIENT: &[Range] = &[Range::new(0, 46, 0)];

const V26_2_POTION_TO_REFERENCE: &[Range] = &[Range::new(0, 46, 0)];

const V26_2_RECIPE_BOOK_CATEGORY_TO_CLIENT: &[Range] = &[Range::new(0, 13, 0)];

const V26_2_RECIPE_BOOK_CATEGORY_TO_REFERENCE: &[Range] = &[Range::new(0, 13, 0)];

const V26_2_RECIPE_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_RECIPE_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_2_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_2_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_2_SENSOR_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 24, 0)];

const V26_2_SENSOR_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 24, 0)];

const V26_2_SLOT_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 11, 0)];

const V26_2_SLOT_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 11, 0)];

const V26_2_SLOT_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_SLOT_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_2_SOUND_EVENT_TO_CLIENT: &[Range] = &[Range::new(0, 492, 0), Range::new(496, 1476, -4)];

const V26_2_SOUND_EVENT_TO_REFERENCE: &[Range] = &[Range::new(0, 492, 0), Range::new(492, 1476, 4)];

const V26_2_SPAWN_CONDITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_SPAWN_CONDITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_2_STAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_2_STAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_2_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_2_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

const V26_2_TEST_FUNCTION_TO_CLIENT: &[Range] = &[Range::new(0, 1, 0)];

const V26_2_TEST_FUNCTION_TO_REFERENCE: &[Range] = &[Range::new(0, 1, 0)];

const V26_2_TEST_INSTANCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_TEST_INSTANCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_2_TRIGGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 58, 0)];

const V26_2_TRIGGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 58, 0)];

const V26_2_VILLAGER_PROFESSION_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_2_VILLAGER_PROFESSION_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_2_VILLAGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_2_VILLAGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

static V26_2: Tables = Tables {
    registries: [
        Some(RegistryTables {
            to_client: V26_2_ACTIVITY_TO_CLIENT,
            to_reference: V26_2_ACTIVITY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ATTRIBUTE_TO_CLIENT,
            to_reference: V26_2_ATTRIBUTE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_2_BLOCK_TO_CLIENT,
            to_reference: V26_2_BLOCK_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_BLOCK_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_2_BLOCK_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        Some(RegistryTables {
            to_client: V26_2_CONSUME_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_2_CONSUME_EFFECT_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        Some(RegistryTables {
            to_client: V26_2_CREATIVE_MODE_TAB_TO_CLIENT,
            to_reference: V26_2_CREATIVE_MODE_TAB_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_CUSTOM_STAT_TO_CLIENT,
            to_reference: V26_2_CUSTOM_STAT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_2_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_DATA_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_2_DATA_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_DEBUG_SUBSCRIPTION_TO_CLIENT,
            to_reference: V26_2_DEBUG_SUBSCRIPTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_DIALOG_ACTION_TYPE_TO_CLIENT,
            to_reference: V26_2_DIALOG_ACTION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_DIALOG_BODY_TYPE_TO_CLIENT,
            to_reference: V26_2_DIALOG_BODY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_DIALOG_TYPE_TO_CLIENT,
            to_reference: V26_2_DIALOG_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_2_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_2_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT,
            to_reference: V26_2_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_2_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_2_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_2_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENTITY_SUB_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_2_ENTITY_SUB_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_2_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_2_FLOAT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_2_FLOAT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_FLUID_TO_CLIENT,
            to_reference: V26_2_FLUID_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_GAME_EVENT_TO_CLIENT,
            to_reference: V26_2_GAME_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_GAME_RULE_TO_CLIENT,
            to_reference: V26_2_GAME_RULE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_HEIGHT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_2_HEIGHT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_INCOMING_RPC_METHODS_TO_CLIENT,
            to_reference: V26_2_INCOMING_RPC_METHODS_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_INPUT_CONTROL_TYPE_TO_CLIENT,
            to_reference: V26_2_INPUT_CONTROL_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_2_ITEM_TO_CLIENT,
            to_reference: V26_2_ITEM_TO_REFERENCE,
        }),
        None,
        None,
        Some(RegistryTables {
            to_client: V26_2_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_2_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_LOOT_POOL_ENTRY_TYPE_TO_CLIENT,
            to_reference: V26_2_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_2_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_MAP_DECORATION_TYPE_TO_CLIENT,
            to_reference: V26_2_MAP_DECORATION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_MEMORY_MODULE_TYPE_TO_CLIENT,
            to_reference: V26_2_MEMORY_MODULE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_MENU_TO_CLIENT,
            to_reference: V26_2_MENU_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_MOB_EFFECT_TO_CLIENT,
            to_reference: V26_2_MOB_EFFECT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_NUMBER_FORMAT_TYPE_TO_CLIENT,
            to_reference: V26_2_NUMBER_FORMAT_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_2_PARTICLE_TYPE_TO_CLIENT,
            to_reference: V26_2_PARTICLE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_PERMISSION_CHECK_TYPE_TO_CLIENT,
            to_reference: V26_2_PERMISSION_CHECK_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_PERMISSION_TYPE_TO_CLIENT,
            to_reference: V26_2_PERMISSION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_POINT_OF_INTEREST_TYPE_TO_CLIENT,
            to_reference: V26_2_POINT_OF_INTEREST_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_POS_RULE_TEST_TO_CLIENT,
            to_reference: V26_2_POS_RULE_TEST_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_POSITION_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_2_POSITION_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_POTION_TO_CLIENT,
            to_reference: V26_2_POTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_RECIPE_BOOK_CATEGORY_TO_CLIENT,
            to_reference: V26_2_RECIPE_BOOK_CATEGORY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_RECIPE_DISPLAY_TO_CLIENT,
            to_reference: V26_2_RECIPE_DISPLAY_TO_REFERENCE,
        }),
        None,
        None,
        Some(RegistryTables {
            to_client: V26_2_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT,
            to_reference: V26_2_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_2_SENSOR_TYPE_TO_CLIENT,
            to_reference: V26_2_SENSOR_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_SLOT_DISPLAY_TO_CLIENT,
            to_reference: V26_2_SLOT_DISPLAY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_SLOT_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_2_SLOT_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_SOUND_EVENT_TO_CLIENT,
            to_reference: V26_2_SOUND_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_SPAWN_CONDITION_TYPE_TO_CLIENT,
            to_reference: V26_2_SPAWN_CONDITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_STAT_TYPE_TO_CLIENT,
            to_reference: V26_2_STAT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_CLIENT,
            to_reference: V26_2_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_TEST_FUNCTION_TO_CLIENT,
            to_reference: V26_2_TEST_FUNCTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_TEST_INSTANCE_TYPE_TO_CLIENT,
            to_reference: V26_2_TEST_INSTANCE_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_2_TRIGGER_TYPE_TO_CLIENT,
            to_reference: V26_2_TRIGGER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_VILLAGER_PROFESSION_TO_CLIENT,
            to_reference: V26_2_VILLAGER_PROFESSION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_2_VILLAGER_TYPE_TO_CLIENT,
            to_reference: V26_2_VILLAGER_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ],
    block_states: V26_2_BLOCK_STATES,
    block_state_count: 32366,
};

const V26_4_BLOCK_STATES: &[Range] = &[
    Range::new(0, 8599, 0),
    Range::new(8599, 34, 411),
    Range::new(8633, 1, 412),
    Range::new(8634, 6128, 413),
    Range::new(14762, 2064, 825),
    Range::new(16826, 9934, 829),
    Range::new(26760, 3758, 841),
    Range::new(30518, 621, 2076),
    Range::new(31139, 2427, 2077),
    Range::new(33566, 2157, 2117),
];

const V26_4_ACTIVITY_TO_CLIENT: &[Range] = &[Range::new(0, 26, 0)];

const V26_4_ACTIVITY_TO_REFERENCE: &[Range] = &[Range::new(0, 26, 0)];

const V26_4_ATTRIBUTE_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_ATTRIBUTE_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_ATTRIBUTE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_ATTRIBUTE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_BLOCK_TO_CLIENT: &[Range] = &[
    Range::new(0, 328, 0),
    Range::new(328, 283, 4),
    Range::new(611, 118, 9),
    Range::new(729, 340, 10),
    Range::new(1069, 47, 11),
    Range::new(1116, 8, 23),
    Range::new(1124, 99, 24),
    Range::new(1223, 63, 25),
];

const V26_4_BLOCK_TO_REFERENCE: &[Range] = &[
    Range::new(0, 328, 0),
    Range::new(332, 283, -4),
    Range::new(620, 118, -9),
    Range::new(739, 340, -10),
    Range::new(1080, 47, -11),
    Range::new(1139, 8, -23),
    Range::new(1148, 99, -24),
    Range::new(1248, 63, -25),
];

const V26_4_BLOCK_ENTITY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 49, 0)];

const V26_4_BLOCK_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 49, 0)];

const V26_4_CONSUME_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_CONSUME_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_CONTEXT_FLOAT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 28, 0)];

const V26_4_CONTEXT_FLOAT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 28, 0)];

const V26_4_CONTEXT_INT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 23, 0)];

const V26_4_CONTEXT_INT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 23, 0)];

const V26_4_CREATIVE_MODE_TAB_TO_CLIENT: &[Range] = &[Range::new(0, 14, 0)];

const V26_4_CREATIVE_MODE_TAB_TO_REFERENCE: &[Range] = &[Range::new(0, 14, 0)];

const V26_4_CUSTOM_STAT_TO_CLIENT: &[Range] = &[Range::new(0, 78, 0)];

const V26_4_CUSTOM_STAT_TO_REFERENCE: &[Range] = &[Range::new(0, 78, 0)];

const V26_4_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_DATA_COMPONENT_TYPE_TO_CLIENT: &[Range] =
    &[Range::new(0, 45, 0), Range::new(45, 77, 1)];

const V26_4_DATA_COMPONENT_TYPE_TO_REFERENCE: &[Range] =
    &[Range::new(0, 45, 0), Range::new(46, 77, -1)];

const V26_4_DEBUG_SUBSCRIPTION_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_DEBUG_SUBSCRIPTION_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_DIALOG_ACTION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_DIALOG_ACTION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_DIALOG_BODY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_DIALOG_BODY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_DIALOG_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_DIALOG_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 31, 0)];

const V26_4_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 31, 0)];

const V26_4_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_ENTITY_SUB_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 25, 0)];

const V26_4_ENTITY_SUB_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 25, 0)];

const V26_4_ENTITY_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 57, 0),
    Range::new(57, 12, 1),
    Range::new(69, 92, 2),
];

const V26_4_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 57, 0),
    Range::new(58, 12, -1),
    Range::new(71, 92, -2),
];

const V26_4_FLOAT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_FLOAT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_FLUID_TO_CLIENT: &[Range] = &[
    Range::new(0, 1, 0),
    Range::new(2, 1, -1),
    Range::new(4, 1, -2),
];

const V26_4_FLUID_TO_REFERENCE: &[Range] = &[
    Range::new(0, 1, 0),
    Range::new(1, 1, 1),
    Range::new(2, 1, 2),
];

const V26_4_GAME_EVENT_TO_CLIENT: &[Range] = &[Range::new(0, 61, 0)];

const V26_4_GAME_EVENT_TO_REFERENCE: &[Range] = &[Range::new(0, 61, 0)];

const V26_4_GAME_RULE_TO_CLIENT: &[Range] = &[Range::new(0, 59, 0)];

const V26_4_GAME_RULE_TO_REFERENCE: &[Range] = &[Range::new(0, 59, 0)];

const V26_4_HEIGHT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_HEIGHT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_INCOMING_RPC_METHODS_TO_CLIENT: &[Range] = &[Range::new(0, 69, 0)];

const V26_4_INCOMING_RPC_METHODS_TO_REFERENCE: &[Range] = &[Range::new(0, 69, 0)];

const V26_4_INPUT_CONTROL_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_INPUT_CONTROL_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_INT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_INT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_ITEM_TO_CLIENT: &[Range] = &[
    Range::new(0, 12, 0),
    Range::new(12, 401, 12),
    Range::new(413, 94, 16),
    Range::new(507, 91, 17),
    Range::new(598, 189, 22),
    Range::new(787, 346, 23),
    Range::new(1133, 193, 24),
    Range::new(1326, 142, 25),
    Range::new(1468, 103, 26),
    Range::new(1571, 87, 28),
];

const V26_4_ITEM_TO_REFERENCE: &[Range] = &[
    Range::new(0, 12, 0),
    Range::new(24, 401, -12),
    Range::new(429, 94, -16),
    Range::new(524, 91, -17),
    Range::new(620, 189, -22),
    Range::new(810, 346, -23),
    Range::new(1157, 193, -24),
    Range::new(1351, 142, -25),
    Range::new(1494, 103, -26),
    Range::new(1599, 87, -28),
];

const V26_4_LOOT_CONDITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 20, 0)];

const V26_4_LOOT_CONDITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 20, 0)];

const V26_4_LOOT_FUNCTION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 42, 0)];

const V26_4_LOOT_FUNCTION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 42, 0)];

const V26_4_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_LOOT_POOL_ENTRY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_MAP_DECORATION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_MAP_DECORATION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_MEMORY_MODULE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 115, 0)];

const V26_4_MEMORY_MODULE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 115, 0)];

const V26_4_MENU_TO_CLIENT: &[Range] = &[Range::new(0, 8, 0), Range::new(8, 17, 1)];

const V26_4_MENU_TO_REFERENCE: &[Range] = &[Range::new(0, 8, 0), Range::new(9, 17, -1)];

const V26_4_MOB_EFFECT_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_MOB_EFFECT_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_NUMBER_FORMAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_NUMBER_FORMAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_OUTGOING_RPC_METHODS_TO_CLIENT: &[Range] = &[Range::new(0, 21, 0)];

const V26_4_OUTGOING_RPC_METHODS_TO_REFERENCE: &[Range] = &[Range::new(0, 21, 0)];

const V26_4_PARTICLE_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 31, 0),
    Range::new(31, 33, 1),
    Range::new(65, 63, 0),
];

const V26_4_PARTICLE_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 31, 0),
    Range::new(32, 33, -1),
    Range::new(65, 63, 0),
];

const V26_4_PERMISSION_CHECK_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_PERMISSION_CHECK_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_PERMISSION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_PERMISSION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_POINT_OF_INTEREST_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 19, 0),
    Range::new(19, 1, 1),
    Range::new(20, 1, -1),
];

const V26_4_POINT_OF_INTEREST_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 19, 0),
    Range::new(19, 1, 1),
    Range::new(20, 1, -1),
];

const V26_4_POS_RULE_TEST_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_POS_RULE_TEST_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_POSITION_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_POSITION_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_POTION_TO_CLIENT: &[Range] = &[Range::new(0, 46, 0)];

const V26_4_POTION_TO_REFERENCE: &[Range] = &[Range::new(0, 46, 0)];

const V26_4_RECIPE_BOOK_CATEGORY_TO_CLIENT: &[Range] = &[Range::new(0, 13, 0)];

const V26_4_RECIPE_BOOK_CATEGORY_TO_REFERENCE: &[Range] = &[Range::new(0, 13, 0)];

const V26_4_RECIPE_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_RECIPE_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_RECIPE_SERIALIZER_TO_CLIENT: &[Range] = &[Range::new(0, 22, 0)];

const V26_4_RECIPE_SERIALIZER_TO_REFERENCE: &[Range] = &[Range::new(0, 22, 0)];

const V26_4_RECIPE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_RECIPE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_SENSOR_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 24, 0)];

const V26_4_SENSOR_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 24, 0)];

const V26_4_SLOT_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 11, 0)];

const V26_4_SLOT_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 11, 0)];

const V26_4_SLOT_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_SLOT_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_SOUND_EVENT_TO_CLIENT: &[Range] = &[
    Range::new(0, 29, 0),
    Range::new(29, 1, 1598),
    Range::new(30, 1, -1),
    Range::new(31, 1, 1600),
    Range::new(32, 1, 1598),
    Range::new(33, 1, 1596),
    Range::new(34, 1, -4),
    Range::new(35, 1, 1593),
    Range::new(36, 1, 1596),
    Range::new(37, 1, 1599),
    Range::new(38, 1, 1597),
    Range::new(39, 1, 1595),
    Range::new(40, 1, 1593),
    Range::new(41, 5, 1556),
    Range::new(46, 1, 1426),
    Range::new(47, 1, -16),
    Range::new(48, 1, 1428),
    Range::new(49, 1, 1426),
    Range::new(50, 1, -18),
    Range::new(51, 1, 1423),
    Range::new(52, 1, 1421),
    Range::new(53, 45, -20),
    Range::new(98, 1, 1599),
    Range::new(99, 1, 1602),
    Range::new(100, 1, 1600),
    Range::new(101, 1, 1598),
    Range::new(102, 1, 1596),
    Range::new(103, 1, 1644),
    Range::new(104, 1, 1647),
    Range::new(105, 1, 1645),
    Range::new(106, 1, 1643),
    Range::new(107, 1, 1641),
    Range::new(108, 9, -30),
    Range::new(117, 1, 1380),
    Range::new(118, 1, 1383),
    Range::new(119, 1, 1381),
    Range::new(120, 1, 1379),
    Range::new(121, 1, 1377),
    Range::new(122, 1, 1901),
    Range::new(123, 1, 1902),
    Range::new(124, 1, 1900),
    Range::new(125, 1, 1722),
    Range::new(126, 1, 1725),
    Range::new(127, 1, 1723),
    Range::new(128, 1, 1721),
    Range::new(129, 1, 1719),
    Range::new(130, 12, -43),
    Range::new(142, 5, 1415),
    Range::new(147, 22, -48),
    Range::new(169, 1, 1558),
    Range::new(170, 1, 1561),
    Range::new(171, 1, 1559),
    Range::new(172, 1, 1557),
    Range::new(173, 1, 1555),
    Range::new(174, 12, -53),
    Range::new(186, 1, 1401),
    Range::new(187, 1, 1404),
    Range::new(188, 1, 1402),
    Range::new(189, 1, 1400),
    Range::new(190, 1, 1398),
    Range::new(191, 31, -58),
    Range::new(222, 1, 339),
    Range::new(223, 18, -59),
    Range::new(241, 2, 1806),
    Range::new(243, 1, -61),
    Range::new(244, 5, 1408),
    Range::new(249, 24, -66),
    Range::new(273, 1, 1349),
    Range::new(274, 1, -67),
    Range::new(275, 1, 1351),
    Range::new(276, 1, 1349),
    Range::new(277, 1, 1347),
    Range::new(278, 1, 1345),
    Range::new(279, 2, -71),
    Range::new(281, 2, -69),
    Range::new(283, 1, -73),
    Range::new(284, 1, -70),
    Range::new(285, 1, -74),
    Range::new(286, 20, -71),
    Range::new(306, 1, 1381),
    Range::new(307, 1, 1384),
    Range::new(308, 1, 1382),
    Range::new(309, 1, 1380),
    Range::new(310, 1, 1378),
    Range::new(311, 1, -76),
    Range::new(312, 1, 1295),
    Range::new(313, 1, 1298),
    Range::new(314, 1, 1296),
    Range::new(315, 1, 1294),
    Range::new(316, 1, 1292),
    Range::new(317, 1, 1540),
    Range::new(318, 1, 1543),
    Range::new(319, 1, 1541),
    Range::new(320, 1, 1539),
    Range::new(321, 1, 1537),
    Range::new(322, 1, 1540),
    Range::new(323, 1, 1543),
    Range::new(324, 1, 1541),
    Range::new(325, 1, 1539),
    Range::new(326, 1, 1537),
    Range::new(327, 1, 1540),
    Range::new(328, 1, 1543),
    Range::new(329, 1, 1541),
    Range::new(330, 1, 1539),
    Range::new(331, 1, 1537),
    Range::new(332, 1, 1541),
    Range::new(333, 1, 1539),
    Range::new(334, 1, 1542),
    Range::new(335, 1, 1540),
    Range::new(336, 1, 1538),
    Range::new(337, 13, -101),
    Range::new(350, 1, -100),
    Range::new(351, 1, -99),
    Range::new(352, 1, -103),
    Range::new(353, 1, -102),
    Range::new(354, 1, -97),
    Range::new(355, 4, -102),
    Range::new(359, 3, -101),
    Range::new(362, 1, 1515),
    Range::new(363, 1, 1518),
    Range::new(364, 1, 1516),
    Range::new(365, 2, -103),
    Range::new(367, 1, 1511),
    Range::new(368, 2, -104),
    Range::new(370, 1, 1509),
    Range::new(371, 3, -105),
    Range::new(374, 5, 1558),
    Range::new(379, 14, -110),
    Range::new(393, 5, 1279),
    Range::new(398, 2, -115),
    Range::new(400, 5, 1267),
    Range::new(405, 25, -120),
    Range::new(430, 1, 1252),
    Range::new(431, 2, 1253),
    Range::new(433, 1, 1250),
    Range::new(434, 1, 1252),
    Range::new(435, 2, -125),
    Range::new(437, 5, 1240),
    Range::new(442, 2, -130),
    Range::new(444, 1, 1048),
    Range::new(445, 1, 1051),
    Range::new(446, 1, 1049),
    Range::new(447, 1, 1047),
    Range::new(448, 1, 1045),
    Range::new(449, 22, -135),
    Range::new(471, 1, 1451),
    Range::new(472, 1, 1454),
    Range::new(473, 1, 1452),
    Range::new(474, 1, -138),
    Range::new(475, 1, 1449),
    Range::new(476, 1, 1447),
    Range::new(477, 20, -140),
    Range::new(497, 1, 1400),
    Range::new(498, 1, 1403),
    Range::new(499, 1, 1401),
    Range::new(500, 2, -143),
    Range::new(502, 2, 1396),
    Range::new(504, 1, -145),
    Range::new(505, 1, 1277),
    Range::new(506, 1, 1280),
    Range::new(507, 1, 1278),
    Range::new(508, 1, 1276),
    Range::new(509, 1, 1274),
    Range::new(510, 1, 1267),
    Range::new(511, 1, 1270),
    Range::new(512, 1, 1268),
    Range::new(513, 1, 1266),
    Range::new(514, 1, 1264),
    Range::new(515, 1, 1272),
    Range::new(516, 1, 1275),
    Range::new(517, 1, 1273),
    Range::new(518, 1, 1271),
    Range::new(519, 1, 1269),
    Range::new(520, 20, -160),
    Range::new(540, 3, 1498),
    Range::new(543, 5, -163),
    Range::new(548, 5, 1109),
    Range::new(553, 1, -168),
    Range::new(554, 5, 1108),
    Range::new(559, 9, -173),
    Range::new(568, 79, -172),
    Range::new(647, 1, 1055),
    Range::new(648, 1, 1058),
    Range::new(649, 1, 1056),
    Range::new(650, 1, 1054),
    Range::new(651, 1, 1052),
    Range::new(652, 11, -177),
    Range::new(663, 10, 1224),
    Range::new(673, 1, 1124),
    Range::new(674, 1, 1127),
    Range::new(675, 1, 1125),
    Range::new(676, 1, 1123),
    Range::new(677, 1, 1121),
    Range::new(678, 1, 1125),
    Range::new(679, 1, 1123),
    Range::new(680, 1, 1126),
    Range::new(681, 1, -195),
    Range::new(682, 1, 1123),
    Range::new(683, 1, 1121),
    Range::new(684, 8, -197),
    Range::new(692, 5, 840),
    Range::new(697, 22, -202),
    Range::new(719, 1, 898),
    Range::new(720, 1, 901),
    Range::new(721, 1, 899),
    Range::new(722, 1, 897),
    Range::new(723, 1, 895),
    Range::new(724, 1, 718),
    Range::new(725, 1, 721),
    Range::new(726, 1, 719),
    Range::new(727, 1, 717),
    Range::new(728, 1, 715),
    Range::new(729, 30, -212),
    Range::new(759, 1, 668),
    Range::new(760, 1, 671),
    Range::new(761, 1, 669),
    Range::new(762, 1, 667),
    Range::new(763, 1, 665),
    Range::new(764, 1, 658),
    Range::new(765, 1, 661),
    Range::new(766, 1, 659),
    Range::new(767, 1, 657),
    Range::new(768, 1, 655),
    Range::new(769, 10, -222),
    Range::new(779, 1, 963),
    Range::new(780, 1, 966),
    Range::new(781, 1, 964),
    Range::new(782, 1, 962),
    Range::new(783, 1, 960),
    Range::new(784, 1, 1049),
    Range::new(785, 1, 1047),
    Range::new(786, 1, 1050),
    Range::new(787, 1, 1048),
    Range::new(788, 1, 1046),
    Range::new(789, 4, -232),
    Range::new(793, 1, 1134),
    Range::new(794, 1, 1137),
    Range::new(795, 1, 1135),
    Range::new(796, 1, 1133),
    Range::new(797, 1, 1131),
    Range::new(798, 1, 1040),
    Range::new(799, 1, 1038),
    Range::new(800, 1, 1041),
    Range::new(801, 1, 1039),
    Range::new(802, 1, 1037),
    Range::new(803, 1, 1040),
    Range::new(804, 1, 1038),
    Range::new(805, 1, 1041),
    Range::new(806, 1, 1039),
    Range::new(807, 1, 1037),
    Range::new(808, 5, 1094),
    Range::new(813, 24, -251),
    Range::new(837, 1, 645),
    Range::new(838, 1, 648),
    Range::new(839, 1, 646),
    Range::new(840, 1, 644),
    Range::new(841, 1, -255),
    Range::new(842, 1, 641),
    Range::new(843, 51, -256),
    Range::new(894, 5, 1053),
    Range::new(899, 17, -261),
    Range::new(916, 1, 551),
    Range::new(917, 1, 554),
    Range::new(918, 1, 552),
    Range::new(919, 1, 550),
    Range::new(920, 1, 548),
    Range::new(921, 1, 591),
    Range::new(922, 1, 594),
    Range::new(923, 1, 592),
    Range::new(924, 1, 590),
    Range::new(925, 1, 588),
    Range::new(926, 2, 1106),
    Range::new(928, 3, -273),
    Range::new(931, 5, 786),
    Range::new(936, 18, -278),
    Range::new(954, 5, 648),
    Range::new(959, 13, -283),
    Range::new(972, 1, 835),
    Range::new(973, 1, 838),
    Range::new(974, 1, 836),
    Range::new(975, 1, 834),
    Range::new(976, 1, 832),
    Range::new(977, 2, 1053),
    Range::new(979, 1, 458),
    Range::new(980, 1, 461),
    Range::new(981, 1, 459),
    Range::new(982, 1, 457),
    Range::new(983, 2, -294),
    Range::new(985, 1, 453),
    Range::new(986, 8, -295),
    Range::new(994, 1, 713),
    Range::new(995, 1, 716),
    Range::new(996, 1, 714),
    Range::new(997, 1, 712),
    Range::new(998, 1, 710),
    Range::new(999, 1, 713),
    Range::new(1000, 1, 716),
    Range::new(1001, 1, 714),
    Range::new(1002, 1, 712),
    Range::new(1003, 1, 710),
    Range::new(1004, 1, 718),
    Range::new(1005, 1, 721),
    Range::new(1006, 1, 719),
    Range::new(1007, 1, 717),
    Range::new(1008, 1, 715),
    Range::new(1009, 1, 808),
    Range::new(1010, 1, 811),
    Range::new(1011, 1, 809),
    Range::new(1012, 1, 807),
    Range::new(1013, 1, 805),
    Range::new(1014, 1, 808),
    Range::new(1015, 1, 811),
    Range::new(1016, 1, 809),
    Range::new(1017, 1, 807),
    Range::new(1018, 1, 805),
    Range::new(1019, 1, 793),
    Range::new(1020, 1, 796),
    Range::new(1021, 1, 794),
    Range::new(1022, 1, 792),
    Range::new(1023, 1, 790),
    Range::new(1024, 17, -325),
    Range::new(1041, 56, -324),
    Range::new(1097, 5, 475),
    Range::new(1102, 2, -329),
    Range::new(1104, 1, 748),
    Range::new(1105, 1, 751),
    Range::new(1106, 1, 749),
    Range::new(1107, 1, 747),
    Range::new(1108, 1, 745),
    Range::new(1109, 10, -334),
    Range::new(1120, 1, 707),
    Range::new(1121, 1, 710),
    Range::new(1122, 1, 708),
    Range::new(1123, 1, 706),
    Range::new(1124, 1, 704),
    Range::new(1125, 10, 392),
    Range::new(1135, 5, 442),
    Range::new(1140, 5, 387),
    Range::new(1145, 5, 397),
    Range::new(1150, 5, 412),
    Range::new(1155, 5, 437),
    Range::new(1160, 5, 407),
    Range::new(1165, 64, -380),
    Range::new(1229, 38, -379),
    Range::new(1267, 1, -376),
    Range::new(1268, 1, -380),
    Range::new(1269, 1, -377),
    Range::new(1270, 2, -381),
    Range::new(1272, 61, -379),
    Range::new(1333, 1, 459),
    Range::new(1334, 1, 462),
    Range::new(1335, 1, 460),
    Range::new(1336, 1, 458),
    Range::new(1337, 1, 456),
    Range::new(1338, 3, -384),
    Range::new(1341, 1, 121),
    Range::new(1342, 1, 124),
    Range::new(1343, 1, 122),
    Range::new(1344, 1, 120),
    Range::new(1345, 1, 118),
    Range::new(1346, 21, -389),
    Range::new(1367, 1, 245),
    Range::new(1368, 1, 248),
    Range::new(1369, 1, 246),
    Range::new(1370, 1, 244),
    Range::new(1371, 1, 242),
    Range::new(1372, 1, 210),
    Range::new(1373, 1, 213),
    Range::new(1374, 1, 211),
    Range::new(1375, 1, 209),
    Range::new(1376, 1, 207),
    Range::new(1377, 1, -399),
    Range::new(1378, 1, 656),
    Range::new(1379, 1, 658),
    Range::new(1380, 1, 656),
    Range::new(1381, 1, 654),
    Range::new(1382, 1, 560),
    Range::new(1383, 1, 563),
    Range::new(1384, 1, 561),
    Range::new(1385, 1, 559),
    Range::new(1386, 1, 557),
    Range::new(1387, 4, -408),
    Range::new(1391, 1, 346),
    Range::new(1392, 1, 349),
    Range::new(1393, 1, 347),
    Range::new(1394, 1, 345),
    Range::new(1395, 1, 343),
    Range::new(1396, 4, -413),
    Range::new(1400, 1, 52),
    Range::new(1401, 1, 55),
    Range::new(1402, 1, 53),
    Range::new(1403, 1, 51),
    Range::new(1404, 1, 49),
    Range::new(1405, 1, -418),
    Range::new(1406, 1, 96),
    Range::new(1407, 1, 99),
    Range::new(1408, 1, 97),
    Range::new(1409, 1, 95),
    Range::new(1410, 1, 93),
    Range::new(1411, 2, -423),
    Range::new(1413, 1, 349),
    Range::new(1414, 1, 352),
    Range::new(1415, 1, 350),
    Range::new(1416, 1, 348),
    Range::new(1417, 1, 346),
    Range::new(1418, 1, -428),
    Range::new(1419, 1, 338),
    Range::new(1420, 1, 341),
    Range::new(1421, 1, 339),
    Range::new(1422, 1, 337),
    Range::new(1423, 1, 335),
    Range::new(1424, 2, -433),
    Range::new(1426, 1, 326),
    Range::new(1427, 1, 329),
    Range::new(1428, 1, 327),
    Range::new(1429, 1, 325),
    Range::new(1430, 1, 323),
    Range::new(1431, 1, 341),
    Range::new(1432, 1, 344),
    Range::new(1433, 1, 342),
    Range::new(1434, 1, 340),
    Range::new(1435, 1, -442),
    Range::new(1436, 1, 337),
    Range::new(1437, 1, 330),
    Range::new(1438, 1, 333),
    Range::new(1439, 1, 331),
    Range::new(1440, 1, 329),
    Range::new(1441, 1, 327),
    Range::new(1442, 7, -448),
    Range::new(1449, 1, 433),
    Range::new(1450, 1, -449),
    Range::new(1451, 1, 435),
    Range::new(1452, 1, 433),
    Range::new(1453, 1, -451),
    Range::new(1454, 1, 430),
    Range::new(1455, 2, -452),
    Range::new(1457, 1, 426),
    Range::new(1458, 3, -453),
    Range::new(1461, 5, 76),
    Range::new(1466, 36, -458),
    Range::new(1502, 1, -25),
    Range::new(1503, 1, -22),
    Range::new(1504, 1, -24),
    Range::new(1505, 1, -26),
    Range::new(1506, 1, -28),
    Range::new(1507, 2, 521),
    Range::new(1509, 1, 223),
    Range::new(1510, 1, 226),
    Range::new(1511, 1, 224),
    Range::new(1512, 1, 222),
    Range::new(1513, 1, 220),
    Range::new(1514, 10, 33),
    Range::new(1524, 1, -480),
    Range::new(1525, 1, 412),
    Range::new(1526, 1, 415),
    Range::new(1527, 1, 413),
    Range::new(1528, 1, 411),
    Range::new(1529, 1, 409),
    Range::new(1530, 6, -485),
    Range::new(1536, 1, 156),
    Range::new(1537, 1, 159),
    Range::new(1538, 1, 157),
    Range::new(1539, 1, 155),
    Range::new(1540, 1, 153),
    Range::new(1541, 31, -490),
    Range::new(1572, 1, -115),
    Range::new(1573, 1, -112),
    Range::new(1574, 5, -492),
    Range::new(1579, 1, -119),
    Range::new(1580, 1, -121),
    Range::new(1581, 1, -123),
    Range::new(1582, 6, -495),
    Range::new(1588, 1, 319),
    Range::new(1589, 1, 322),
    Range::new(1590, 1, 320),
    Range::new(1591, 1, 318),
    Range::new(1592, 1, 316),
    Range::new(1593, 7, -500),
    Range::new(1600, 1, -168),
    Range::new(1601, 2, -501),
    Range::new(1603, 1, -167),
    Range::new(1604, 1, -169),
    Range::new(1605, 1, -171),
    Range::new(1606, 2, -504),
    Range::new(1608, 1, -175),
    Range::new(1609, 4, -505),
    Range::new(1613, 5, 349),
    Range::new(1618, 1, -510),
    Range::new(1619, 2, 407),
    Range::new(1621, 24, -512),
    Range::new(1645, 6, -8),
    Range::new(1651, 1, -5),
    Range::new(1652, 1, -7),
    Range::new(1653, 1, -9),
    Range::new(1654, 1, -11),
    Range::new(1655, 1, -8),
    Range::new(1656, 1, -5),
    Range::new(1657, 1, -7),
    Range::new(1658, 1, -9),
    Range::new(1659, 1, -11),
    Range::new(1660, 23, -527),
    Range::new(1683, 1, 234),
    Range::new(1684, 4, -528),
    Range::new(1688, 1, 233),
    Range::new(1689, 1, 231),
    Range::new(1690, 3, -530),
    Range::new(1693, 1, 226),
    Range::new(1694, 1, 224),
    Range::new(1695, 28, -532),
    Range::new(1723, 1, -216),
    Range::new(1724, 1, -213),
    Range::new(1725, 1, -215),
    Range::new(1726, 1, -217),
    Range::new(1727, 1, -219),
    Range::new(1728, 1, 294),
    Range::new(1729, 36, -538),
    Range::new(1765, 1, -278),
    Range::new(1766, 1, -275),
    Range::new(1767, 1, -277),
    Range::new(1768, 1, -279),
    Range::new(1769, 1, -281),
    Range::new(1770, 1, 142),
    Range::new(1771, 1, -544),
    Range::new(1772, 1, 144),
    Range::new(1773, 1, 142),
    Range::new(1774, 1, 140),
    Range::new(1775, 1, 138),
    Range::new(1776, 19, -548),
    Range::new(1795, 1, -543),
    Range::new(1796, 3, -549),
    Range::new(1799, 4, -546),
    Range::new(1803, 2, -553),
    Range::new(1805, 1, -547),
    Range::new(1806, 1, -549),
    Range::new(1807, 50, -548),
    Range::new(1857, 1, -440),
    Range::new(1858, 1, -437),
    Range::new(1859, 1, -439),
    Range::new(1860, 1, -441),
    Range::new(1861, 1, -443),
    Range::new(1862, 1, -415),
    Range::new(1863, 1, -412),
    Range::new(1864, 1, -414),
    Range::new(1865, 1, -416),
    Range::new(1866, 1, -418),
    Range::new(1867, 31, -558),
    Range::new(1898, 18, -557),
    Range::new(1916, 10, 36),
    Range::new(1926, 4, -567),
    Range::new(1930, 5, 37),
    Range::new(1935, 37, -572),
    Range::new(1972, 1, 69),
    Range::new(1973, 1, 71),
    Range::new(1974, 1, 69),
    Range::new(1975, 1, 67),
    Range::new(1976, 1, -576),
    Range::new(1977, 1, -5),
    Range::new(1978, 2, -3),
    Range::new(1980, 1, -6),
    Range::new(1981, 1, -8),
    Range::new(1982, 1, -581),
    Range::new(1983, 1, -6),
    Range::new(1984, 1, -582),
    Range::new(1985, 4, -7),
    Range::new(1989, 2, 56),
];

const V26_4_SOUND_EVENT_TO_REFERENCE: &[Range] = &[
    Range::new(0, 29, 0),
    Range::new(29, 1, 1),
    Range::new(30, 1, 4),
    Range::new(31, 1, 16),
    Range::new(32, 1, 18),
    Range::new(33, 45, 20),
    Range::new(78, 9, 30),
    Range::new(87, 12, 43),
    Range::new(99, 22, 48),
    Range::new(121, 12, 53),
    Range::new(133, 31, 58),
    Range::new(164, 18, 59),
    Range::new(182, 1, 61),
    Range::new(183, 24, 66),
    Range::new(207, 1, 67),
    Range::new(208, 2, 71),
    Range::new(210, 1, 73),
    Range::new(211, 1, 74),
    Range::new(212, 2, 69),
    Range::new(214, 1, 70),
    Range::new(215, 20, 71),
    Range::new(235, 1, 76),
    Range::new(236, 13, 101),
    Range::new(249, 1, 103),
    Range::new(250, 1, 100),
    Range::new(251, 1, 102),
    Range::new(252, 1, 99),
    Range::new(253, 4, 102),
    Range::new(257, 1, 97),
    Range::new(258, 3, 101),
    Range::new(262, 2, 103),
    Range::new(264, 2, 104),
    Range::new(266, 3, 105),
    Range::new(269, 14, 110),
    Range::new(283, 2, 115),
    Range::new(285, 25, 120),
    Range::new(310, 2, 125),
    Range::new(312, 2, 130),
    Range::new(314, 22, 135),
    Range::new(336, 1, 138),
    Range::new(337, 20, 140),
    Range::new(357, 2, 143),
    Range::new(359, 1, 145),
    Range::new(360, 20, 160),
    Range::new(380, 5, 163),
    Range::new(385, 1, 168),
    Range::new(386, 9, 173),
    Range::new(396, 79, 172),
    Range::new(475, 11, 177),
    Range::new(486, 1, 195),
    Range::new(487, 8, 197),
    Range::new(495, 22, 202),
    Range::new(517, 30, 212),
    Range::new(547, 10, 222),
    Range::new(557, 4, 232),
    Range::new(561, 1, -339),
    Range::new(562, 24, 251),
    Range::new(586, 1, 255),
    Range::new(587, 51, 256),
    Range::new(638, 17, 261),
    Range::new(655, 3, 273),
    Range::new(658, 18, 278),
    Range::new(676, 13, 283),
    Range::new(689, 2, 294),
    Range::new(691, 8, 295),
    Range::new(699, 17, 325),
    Range::new(717, 56, 324),
    Range::new(773, 2, 329),
    Range::new(775, 10, 334),
    Range::new(785, 64, 380),
    Range::new(850, 38, 379),
    Range::new(888, 1, 380),
    Range::new(889, 2, 381),
    Range::new(891, 1, 376),
    Range::new(892, 1, 377),
    Range::new(893, 61, 379),
    Range::new(954, 3, 384),
    Range::new(957, 21, 389),
    Range::new(978, 1, 399),
    Range::new(979, 4, 408),
    Range::new(983, 4, 413),
    Range::new(987, 1, 418),
    Range::new(988, 2, 423),
    Range::new(990, 1, 428),
    Range::new(991, 2, 433),
    Range::new(993, 1, 442),
    Range::new(994, 7, 448),
    Range::new(1001, 1, 449),
    Range::new(1002, 1, 451),
    Range::new(1003, 2, 452),
    Range::new(1005, 3, 453),
    Range::new(1008, 36, 458),
    Range::new(1044, 1, 480),
    Range::new(1045, 6, 485),
    Range::new(1051, 31, 490),
    Range::new(1082, 5, 492),
    Range::new(1087, 6, 495),
    Range::new(1093, 7, 500),
    Range::new(1100, 2, 501),
    Range::new(1102, 2, 504),
    Range::new(1104, 4, 505),
    Range::new(1108, 1, 510),
    Range::new(1109, 24, 512),
    Range::new(1133, 23, 527),
    Range::new(1156, 4, 528),
    Range::new(1160, 3, 530),
    Range::new(1163, 28, 532),
    Range::new(1191, 36, 538),
    Range::new(1227, 1, 544),
    Range::new(1228, 19, 548),
    Range::new(1247, 3, 549),
    Range::new(1250, 2, 553),
    Range::new(1252, 1, 543),
    Range::new(1253, 4, 546),
    Range::new(1257, 1, 549),
    Range::new(1258, 1, 547),
    Range::new(1259, 50, 548),
    Range::new(1309, 31, 558),
    Range::new(1341, 18, 557),
    Range::new(1359, 4, 567),
    Range::new(1363, 37, 572),
    Range::new(1400, 1, 576),
    Range::new(1401, 1, 581),
    Range::new(1402, 1, 582),
    Range::new(1417, 1, 440),
    Range::new(1418, 1, 443),
    Range::new(1419, 1, 441),
    Range::new(1420, 1, 439),
    Range::new(1421, 1, 437),
    Range::new(1422, 1, -658),
    Range::new(1423, 1, -655),
    Range::new(1424, 1, -657),
    Range::new(1425, 1, -659),
    Range::new(1426, 1, -661),
    Range::new(1427, 1, -668),
    Range::new(1428, 1, -665),
    Range::new(1429, 1, -667),
    Range::new(1430, 1, -669),
    Range::new(1431, 1, -671),
    Range::new(1432, 1, 168),
    Range::new(1433, 1, 175),
    Range::new(1434, 1, 171),
    Range::new(1435, 1, 169),
    Range::new(1436, 1, 167),
    Range::new(1437, 1, -458),
    Range::new(1438, 1, -453),
    Range::new(1439, 1, -457),
    Range::new(1440, 1, -459),
    Range::new(1441, 1, -461),
    Range::new(1442, 1, -718),
    Range::new(1443, 1, -715),
    Range::new(1444, 1, -717),
    Range::new(1445, 1, -719),
    Range::new(1446, 1, -721),
    Range::new(1447, 1, 415),
    Range::new(1448, 1, 418),
    Range::new(1449, 1, 416),
    Range::new(1450, 1, 414),
    Range::new(1451, 1, 412),
    Range::new(1452, 1, -52),
    Range::new(1453, 1, -49),
    Range::new(1454, 1, -51),
    Range::new(1455, 1, -53),
    Range::new(1456, 1, -55),
    Range::new(1457, 1, 115),
    Range::new(1458, 1, 123),
    Range::new(1459, 1, 121),
    Range::new(1460, 1, 119),
    Range::new(1461, 1, 112),
    Range::new(1462, 1, -121),
    Range::new(1463, 1, -118),
    Range::new(1464, 1, -120),
    Range::new(1465, 1, -122),
    Range::new(1466, 1, -124),
    Range::new(1467, 1, -551),
    Range::new(1468, 1, -548),
    Range::new(1469, 1, -550),
    Range::new(1470, 1, -552),
    Range::new(1471, 1, -554),
    Range::new(1472, 1, -1426),
    Range::new(1473, 1, -1421),
    Range::new(1474, 1, -1423),
    Range::new(1475, 1, -1426),
    Range::new(1476, 1, -1428),
    Range::new(1477, 1, 25),
    Range::new(1478, 1, 28),
    Range::new(1479, 1, 26),
    Range::new(1480, 1, 24),
    Range::new(1481, 1, 22),
    Range::new(1482, 1, -645),
    Range::new(1483, 1, -641),
    Range::new(1484, 1, -644),
    Range::new(1485, 1, -646),
    Range::new(1486, 1, -648),
    Range::new(1487, 1, 278),
    Range::new(1488, 1, 281),
    Range::new(1489, 1, 279),
    Range::new(1490, 1, 277),
    Range::new(1491, 1, 275),
    Range::new(1492, 1, -1048),
    Range::new(1493, 1, -1045),
    Range::new(1494, 1, -1047),
    Range::new(1495, 1, -1049),
    Range::new(1496, 1, -1051),
    Range::new(1497, 1, -1380),
    Range::new(1498, 1, -1377),
    Range::new(1499, 1, -1379),
    Range::new(1500, 1, -1381),
    Range::new(1501, 1, -1383),
    Range::new(1502, 1, -96),
    Range::new(1503, 1, -93),
    Range::new(1504, 1, -95),
    Range::new(1505, 1, -97),
    Range::new(1506, 1, -99),
    Range::new(1507, 1, 216),
    Range::new(1508, 1, 219),
    Range::new(1509, 1, 217),
    Range::new(1510, 1, 215),
    Range::new(1511, 1, 213),
    Range::new(1512, 1, -591),
    Range::new(1513, 1, -588),
    Range::new(1514, 1, -590),
    Range::new(1515, 1, -592),
    Range::new(1516, 1, -594),
    Range::new(1517, 10, -392),
    Range::new(1527, 5, -387),
    Range::new(1532, 5, -840),
    Range::new(1537, 5, -76),
    Range::new(1542, 5, -397),
    Range::new(1547, 10, -33),
    Range::new(1557, 5, -1415),
    Range::new(1562, 5, -412),
    Range::new(1567, 5, -407),
    Range::new(1572, 5, -475),
    Range::new(1577, 5, -442),
    Range::new(1582, 1, -210),
    Range::new(1583, 1, -207),
    Range::new(1584, 1, -209),
    Range::new(1585, 1, -211),
    Range::new(1586, 1, -213),
    Range::new(1587, 1, -1401),
    Range::new(1588, 1, -1398),
    Range::new(1589, 1, -1400),
    Range::new(1590, 1, -1402),
    Range::new(1591, 1, -1404),
    Range::new(1592, 5, -437),
    Range::new(1597, 5, -1556),
    Range::new(1602, 5, -648),
    Range::new(1607, 1, -1295),
    Range::new(1608, 1, -1292),
    Range::new(1609, 1, -1294),
    Range::new(1610, 1, -1296),
    Range::new(1611, 1, -1298),
    Range::new(1612, 1, -245),
    Range::new(1613, 1, -242),
    Range::new(1614, 1, -244),
    Range::new(1615, 1, -246),
    Range::new(1616, 1, -248),
    Range::new(1617, 1, -898),
    Range::new(1618, 1, -895),
    Range::new(1619, 1, -897),
    Range::new(1620, 1, -899),
    Range::new(1621, 1, -901),
    Range::new(1622, 1, -1349),
    Range::new(1623, 1, -1345),
    Range::new(1624, 1, -1347),
    Range::new(1625, 1, -1349),
    Range::new(1626, 1, -1351),
    Range::new(1627, 1, -1598),
    Range::new(1628, 1, -1593),
    Range::new(1629, 1, -1596),
    Range::new(1630, 1, -1598),
    Range::new(1631, 1, -1600),
    Range::new(1632, 1, -1596),
    Range::new(1633, 1, -1593),
    Range::new(1634, 1, -1595),
    Range::new(1635, 1, -1597),
    Range::new(1636, 1, -1599),
    Range::new(1637, 6, 8),
    Range::new(1643, 1, 11),
    Range::new(1644, 1, 9),
    Range::new(1645, 1, 7),
    Range::new(1646, 1, 5),
    Range::new(1647, 1, 8),
    Range::new(1648, 1, 11),
    Range::new(1649, 1, 9),
    Range::new(1650, 1, 7),
    Range::new(1651, 1, 5),
    Range::new(1652, 5, -1408),
    Range::new(1657, 5, -1109),
    Range::new(1662, 5, -1108),
    Range::new(1667, 5, -1267),
    Range::new(1672, 5, -1279),
    Range::new(1677, 5, -1240),
    Range::new(1682, 1, -1252),
    Range::new(1683, 1, -1250),
    Range::new(1684, 2, -1253),
    Range::new(1686, 1, -1252),
    Range::new(1687, 1, -1381),
    Range::new(1688, 1, -1378),
    Range::new(1689, 1, -1380),
    Range::new(1690, 1, -1382),
    Range::new(1691, 1, -1384),
    Range::new(1692, 1, -156),
    Range::new(1693, 1, -153),
    Range::new(1694, 1, -155),
    Range::new(1695, 1, -157),
    Range::new(1696, 1, -159),
    Range::new(1697, 1, -1599),
    Range::new(1698, 1, -1596),
    Range::new(1699, 1, -1598),
    Range::new(1700, 1, -1600),
    Range::new(1701, 1, -1602),
    Range::new(1702, 1, -1055),
    Range::new(1703, 1, -1052),
    Range::new(1704, 1, -1054),
    Range::new(1705, 1, -1056),
    Range::new(1706, 1, -1058),
    Range::new(1707, 1, -713),
    Range::new(1708, 1, -710),
    Range::new(1709, 1, -712),
    Range::new(1710, 1, -714),
    Range::new(1711, 1, -716),
    Range::new(1712, 1, -713),
    Range::new(1713, 1, -710),
    Range::new(1714, 1, -712),
    Range::new(1715, 1, -714),
    Range::new(1716, 1, -716),
    Range::new(1717, 5, -786),
    Range::new(1722, 1, -718),
    Range::new(1723, 1, -715),
    Range::new(1724, 1, -717),
    Range::new(1725, 1, -719),
    Range::new(1726, 1, -721),
    Range::new(1727, 1, -1558),
    Range::new(1728, 1, -1555),
    Range::new(1729, 1, -1557),
    Range::new(1730, 1, -1559),
    Range::new(1731, 1, -1561),
    Range::new(1732, 1, -223),
    Range::new(1733, 1, -220),
    Range::new(1734, 1, -222),
    Range::new(1735, 1, -224),
    Range::new(1736, 1, -226),
    Range::new(1737, 1, -346),
    Range::new(1738, 1, -343),
    Range::new(1739, 1, -345),
    Range::new(1740, 1, -347),
    Range::new(1741, 1, -349),
    Range::new(1742, 1, -963),
    Range::new(1743, 1, -960),
    Range::new(1744, 1, -962),
    Range::new(1745, 1, -964),
    Range::new(1746, 1, -966),
    Range::new(1747, 1, -1644),
    Range::new(1748, 1, -1641),
    Range::new(1749, 1, -1643),
    Range::new(1750, 1, -1645),
    Range::new(1751, 1, -1647),
    Range::new(1752, 1, -326),
    Range::new(1753, 1, -323),
    Range::new(1754, 1, -325),
    Range::new(1755, 1, -327),
    Range::new(1756, 1, -329),
    Range::new(1757, 1, -338),
    Range::new(1758, 1, -335),
    Range::new(1759, 1, -337),
    Range::new(1760, 1, -339),
    Range::new(1761, 1, -341),
    Range::new(1762, 1, -349),
    Range::new(1763, 1, -346),
    Range::new(1764, 1, -348),
    Range::new(1765, 1, -350),
    Range::new(1766, 1, -352),
    Range::new(1767, 1, -330),
    Range::new(1768, 1, -327),
    Range::new(1769, 1, -329),
    Range::new(1770, 1, -331),
    Range::new(1771, 1, -333),
    Range::new(1772, 1, -341),
    Range::new(1773, 1, -337),
    Range::new(1774, 1, -340),
    Range::new(1775, 1, -342),
    Range::new(1776, 1, -344),
    Range::new(1777, 1, -1267),
    Range::new(1778, 1, -1264),
    Range::new(1779, 1, -1266),
    Range::new(1780, 1, -1268),
    Range::new(1781, 1, -1270),
    Range::new(1782, 1, -1277),
    Range::new(1783, 1, -1274),
    Range::new(1784, 1, -1276),
    Range::new(1785, 1, -1278),
    Range::new(1786, 1, -1280),
    Range::new(1787, 1, -1272),
    Range::new(1788, 1, -1269),
    Range::new(1789, 1, -1271),
    Range::new(1790, 1, -1273),
    Range::new(1791, 1, -1275),
    Range::new(1792, 1, -459),
    Range::new(1793, 1, -456),
    Range::new(1794, 1, -458),
    Range::new(1795, 1, -460),
    Range::new(1796, 1, -462),
    Range::new(1797, 1, -1124),
    Range::new(1798, 1, -1121),
    Range::new(1799, 1, -1123),
    Range::new(1800, 1, -1125),
    Range::new(1801, 1, -1127),
    Range::new(1802, 1, -1123),
    Range::new(1803, 1, -1125),
    Range::new(1804, 1, -1121),
    Range::new(1805, 1, -1123),
    Range::new(1806, 1, -1126),
    Range::new(1807, 1, -835),
    Range::new(1808, 1, -832),
    Range::new(1809, 1, -834),
    Range::new(1810, 1, -836),
    Range::new(1811, 1, -838),
    Range::new(1812, 1, -793),
    Range::new(1813, 1, -790),
    Range::new(1814, 1, -792),
    Range::new(1815, 1, -794),
    Range::new(1816, 1, -796),
    Range::new(1817, 1, -808),
    Range::new(1818, 1, -805),
    Range::new(1819, 1, -807),
    Range::new(1820, 1, -809),
    Range::new(1821, 1, -811),
    Range::new(1822, 1, -808),
    Range::new(1823, 1, -805),
    Range::new(1824, 1, -807),
    Range::new(1825, 1, -809),
    Range::new(1826, 1, -811),
    Range::new(1827, 1, -707),
    Range::new(1828, 1, -704),
    Range::new(1829, 1, -706),
    Range::new(1830, 1, -708),
    Range::new(1831, 1, -710),
    Range::new(1832, 1, -1047),
    Range::new(1833, 1, -1049),
    Range::new(1834, 1, -1046),
    Range::new(1835, 1, -1048),
    Range::new(1836, 1, -1050),
    Range::new(1837, 1, -1038),
    Range::new(1838, 1, -1040),
    Range::new(1839, 1, -1037),
    Range::new(1840, 1, -1039),
    Range::new(1841, 1, -1041),
    Range::new(1842, 1, -1038),
    Range::new(1843, 1, -1040),
    Range::new(1844, 1, -1037),
    Range::new(1845, 1, -1039),
    Range::new(1846, 1, -1041),
    Range::new(1847, 1, -1722),
    Range::new(1848, 1, -1719),
    Range::new(1849, 1, -1721),
    Range::new(1850, 1, -1723),
    Range::new(1851, 1, -1725),
    Range::new(1852, 1, -748),
    Range::new(1853, 1, -745),
    Range::new(1854, 1, -747),
    Range::new(1855, 1, -749),
    Range::new(1856, 1, -751),
    Range::new(1857, 1, -1540),
    Range::new(1858, 1, -1537),
    Range::new(1859, 1, -1539),
    Range::new(1860, 1, -1541),
    Range::new(1861, 1, -1543),
    Range::new(1862, 1, -1540),
    Range::new(1863, 1, -1537),
    Range::new(1864, 1, -1539),
    Range::new(1865, 1, -1541),
    Range::new(1866, 1, -1543),
    Range::new(1867, 1, -1540),
    Range::new(1868, 1, -1537),
    Range::new(1869, 1, -1539),
    Range::new(1870, 1, -1541),
    Range::new(1871, 1, -1543),
    Range::new(1872, 1, -1539),
    Range::new(1873, 1, -1541),
    Range::new(1874, 1, -1538),
    Range::new(1875, 1, -1540),
    Range::new(1876, 1, -1542),
    Range::new(1877, 1, -1515),
    Range::new(1878, 1, -1511),
    Range::new(1879, 1, -1509),
    Range::new(1880, 1, -1516),
    Range::new(1881, 1, -1518),
    Range::new(1882, 1, -433),
    Range::new(1883, 1, -426),
    Range::new(1884, 1, -430),
    Range::new(1885, 1, -433),
    Range::new(1886, 1, -435),
    Range::new(1887, 10, -1224),
    Range::new(1897, 1, -1400),
    Range::new(1898, 2, -1396),
    Range::new(1900, 1, -1401),
    Range::new(1901, 1, -1403),
    Range::new(1902, 5, -1094),
    Range::new(1907, 1, -319),
    Range::new(1908, 1, -316),
    Range::new(1909, 1, -318),
    Range::new(1910, 1, -320),
    Range::new(1911, 1, -322),
    Range::new(1912, 1, -142),
    Range::new(1913, 1, -138),
    Range::new(1914, 1, -140),
    Range::new(1915, 1, -142),
    Range::new(1916, 1, -144),
    Range::new(1917, 1, -234),
    Range::new(1918, 1, -224),
    Range::new(1919, 1, -226),
    Range::new(1920, 1, -231),
    Range::new(1921, 1, -233),
    Range::new(1922, 1, -1451),
    Range::new(1923, 1, -1447),
    Range::new(1924, 1, -1449),
    Range::new(1925, 1, -1452),
    Range::new(1926, 1, -1454),
    Range::new(1927, 1, -1134),
    Range::new(1928, 1, -1131),
    Range::new(1929, 1, -1133),
    Range::new(1930, 1, -1135),
    Range::new(1931, 1, -1137),
    Range::new(1932, 5, -1558),
    Range::new(1937, 1, -412),
    Range::new(1938, 1, -409),
    Range::new(1939, 1, -411),
    Range::new(1940, 1, -413),
    Range::new(1941, 1, -415),
    Range::new(1942, 1, -560),
    Range::new(1943, 1, -557),
    Range::new(1944, 1, -559),
    Range::new(1945, 1, -561),
    Range::new(1946, 1, -563),
    Range::new(1947, 5, -1053),
    Range::new(1952, 10, -36),
    Range::new(1962, 5, -349),
    Range::new(1967, 5, -37),
    Range::new(1972, 1, 5),
    Range::new(1973, 1, 8),
    Range::new(1974, 1, 6),
    Range::new(1975, 2, 3),
    Range::new(1977, 1, 6),
    Range::new(1978, 4, 7),
    Range::new(2022, 1, -294),
    Range::new(2023, 1, -1901),
    Range::new(2024, 1, -1900),
    Range::new(2025, 1, -1902),
    Range::new(2026, 2, -407),
    Range::new(2028, 2, -521),
    Range::new(2030, 2, -1053),
    Range::new(2032, 2, -1106),
    Range::new(2034, 1, -656),
    Range::new(2035, 1, -654),
    Range::new(2036, 1, -656),
    Range::new(2037, 1, -658),
    Range::new(2038, 3, -1498),
    Range::new(2041, 1, -69),
    Range::new(2042, 1, -67),
    Range::new(2043, 1, -69),
    Range::new(2044, 1, -71),
    Range::new(2045, 2, -56),
    Range::new(2047, 2, -1806),
];

const V26_4_SPAWN_CONDITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_SPAWN_CONDITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_STAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_STAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_4_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

const V26_4_TEST_FUNCTION_TO_CLIENT: &[Range] = &[Range::new(0, 1, 0)];

const V26_4_TEST_FUNCTION_TO_REFERENCE: &[Range] = &[Range::new(0, 1, 0)];

const V26_4_TEST_INSTANCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_TEST_INSTANCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_TRIGGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 58, 0)];

const V26_4_TRIGGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 58, 0)];

const V26_4_VILLAGER_PROFESSION_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_VILLAGER_PROFESSION_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_VILLAGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_4_VILLAGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

static V26_4: Tables = Tables {
    registries: [
        Some(RegistryTables {
            to_client: V26_4_ACTIVITY_TO_CLIENT,
            to_reference: V26_4_ACTIVITY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ATTRIBUTE_TO_CLIENT,
            to_reference: V26_4_ATTRIBUTE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ATTRIBUTE_TYPE_TO_CLIENT,
            to_reference: V26_4_ATTRIBUTE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_BLOCK_TO_CLIENT,
            to_reference: V26_4_BLOCK_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_BLOCK_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_4_BLOCK_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        Some(RegistryTables {
            to_client: V26_4_CONSUME_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_CONSUME_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_CONTEXT_FLOAT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_CONTEXT_FLOAT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_CONTEXT_INT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_CONTEXT_INT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_CREATIVE_MODE_TAB_TO_CLIENT,
            to_reference: V26_4_CREATIVE_MODE_TAB_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_CUSTOM_STAT_TO_CLIENT,
            to_reference: V26_4_CUSTOM_STAT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_4_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_DATA_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_4_DATA_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_DEBUG_SUBSCRIPTION_TO_CLIENT,
            to_reference: V26_4_DEBUG_SUBSCRIPTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_DIALOG_ACTION_TYPE_TO_CLIENT,
            to_reference: V26_4_DIALOG_ACTION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_DIALOG_BODY_TYPE_TO_CLIENT,
            to_reference: V26_4_DIALOG_BODY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_DIALOG_TYPE_TO_CLIENT,
            to_reference: V26_4_DIALOG_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_4_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT,
            to_reference: V26_4_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENTITY_SUB_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_4_ENTITY_SUB_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_4_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_FLOAT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_FLOAT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_FLUID_TO_CLIENT,
            to_reference: V26_4_FLUID_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_GAME_EVENT_TO_CLIENT,
            to_reference: V26_4_GAME_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_GAME_RULE_TO_CLIENT,
            to_reference: V26_4_GAME_RULE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_HEIGHT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_HEIGHT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_INCOMING_RPC_METHODS_TO_CLIENT,
            to_reference: V26_4_INCOMING_RPC_METHODS_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_INPUT_CONTROL_TYPE_TO_CLIENT,
            to_reference: V26_4_INPUT_CONTROL_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_INT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_INT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_ITEM_TO_CLIENT,
            to_reference: V26_4_ITEM_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_LOOT_CONDITION_TYPE_TO_CLIENT,
            to_reference: V26_4_LOOT_CONDITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_LOOT_FUNCTION_TYPE_TO_CLIENT,
            to_reference: V26_4_LOOT_FUNCTION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_LOOT_POOL_ENTRY_TYPE_TO_CLIENT,
            to_reference: V26_4_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_MAP_DECORATION_TYPE_TO_CLIENT,
            to_reference: V26_4_MAP_DECORATION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_MEMORY_MODULE_TYPE_TO_CLIENT,
            to_reference: V26_4_MEMORY_MODULE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_MENU_TO_CLIENT,
            to_reference: V26_4_MENU_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_MOB_EFFECT_TO_CLIENT,
            to_reference: V26_4_MOB_EFFECT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_NUMBER_FORMAT_TYPE_TO_CLIENT,
            to_reference: V26_4_NUMBER_FORMAT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_OUTGOING_RPC_METHODS_TO_CLIENT,
            to_reference: V26_4_OUTGOING_RPC_METHODS_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_PARTICLE_TYPE_TO_CLIENT,
            to_reference: V26_4_PARTICLE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_PERMISSION_CHECK_TYPE_TO_CLIENT,
            to_reference: V26_4_PERMISSION_CHECK_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_PERMISSION_TYPE_TO_CLIENT,
            to_reference: V26_4_PERMISSION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_POINT_OF_INTEREST_TYPE_TO_CLIENT,
            to_reference: V26_4_POINT_OF_INTEREST_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_POS_RULE_TEST_TO_CLIENT,
            to_reference: V26_4_POS_RULE_TEST_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_POSITION_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_4_POSITION_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_POTION_TO_CLIENT,
            to_reference: V26_4_POTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_RECIPE_BOOK_CATEGORY_TO_CLIENT,
            to_reference: V26_4_RECIPE_BOOK_CATEGORY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_RECIPE_DISPLAY_TO_CLIENT,
            to_reference: V26_4_RECIPE_DISPLAY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_RECIPE_SERIALIZER_TO_CLIENT,
            to_reference: V26_4_RECIPE_SERIALIZER_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_RECIPE_TYPE_TO_CLIENT,
            to_reference: V26_4_RECIPE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT,
            to_reference: V26_4_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_SENSOR_TYPE_TO_CLIENT,
            to_reference: V26_4_SENSOR_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_SLOT_DISPLAY_TO_CLIENT,
            to_reference: V26_4_SLOT_DISPLAY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_SLOT_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_4_SLOT_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_SOUND_EVENT_TO_CLIENT,
            to_reference: V26_4_SOUND_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_SPAWN_CONDITION_TYPE_TO_CLIENT,
            to_reference: V26_4_SPAWN_CONDITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_STAT_TYPE_TO_CLIENT,
            to_reference: V26_4_STAT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_CLIENT,
            to_reference: V26_4_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_TEST_FUNCTION_TO_CLIENT,
            to_reference: V26_4_TEST_FUNCTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_TEST_INSTANCE_TYPE_TO_CLIENT,
            to_reference: V26_4_TEST_INSTANCE_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_TRIGGER_TYPE_TO_CLIENT,
            to_reference: V26_4_TRIGGER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_VILLAGER_PROFESSION_TO_CLIENT,
            to_reference: V26_4_VILLAGER_PROFESSION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_VILLAGER_TYPE_TO_CLIENT,
            to_reference: V26_4_VILLAGER_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ],
    block_states: V26_4_BLOCK_STATES,
    block_state_count: 37840,
};

const V26_4_1_BLOCK_STATES: &[Range] = &[
    Range::new(0, 8599, 0),
    Range::new(8599, 34, 411),
    Range::new(8633, 1, 412),
    Range::new(8634, 6128, 413),
    Range::new(14762, 2064, 825),
    Range::new(16826, 9934, 829),
    Range::new(26760, 3758, 841),
    Range::new(30518, 621, 2076),
    Range::new(31139, 2427, 2077),
    Range::new(33566, 2157, 2117),
];

const V26_4_1_ACTIVITY_TO_CLIENT: &[Range] = &[Range::new(0, 26, 0)];

const V26_4_1_ACTIVITY_TO_REFERENCE: &[Range] = &[Range::new(0, 26, 0)];

const V26_4_1_ATTRIBUTE_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_1_ATTRIBUTE_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_1_ATTRIBUTE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_ATTRIBUTE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_BLOCK_TO_CLIENT: &[Range] = &[
    Range::new(0, 328, 0),
    Range::new(328, 283, 4),
    Range::new(611, 118, 9),
    Range::new(729, 340, 10),
    Range::new(1069, 47, 11),
    Range::new(1116, 8, 23),
    Range::new(1124, 99, 24),
    Range::new(1223, 63, 25),
];

const V26_4_1_BLOCK_TO_REFERENCE: &[Range] = &[
    Range::new(0, 328, 0),
    Range::new(332, 283, -4),
    Range::new(620, 118, -9),
    Range::new(739, 340, -10),
    Range::new(1080, 47, -11),
    Range::new(1139, 8, -23),
    Range::new(1148, 99, -24),
    Range::new(1248, 63, -25),
];

const V26_4_1_BLOCK_ENTITY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 49, 0)];

const V26_4_1_BLOCK_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 49, 0)];

const V26_4_1_CONSUME_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_1_CONSUME_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_1_CONTEXT_FLOAT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 28, 0)];

const V26_4_1_CONTEXT_FLOAT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 28, 0)];

const V26_4_1_CONTEXT_INT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 23, 0)];

const V26_4_1_CONTEXT_INT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 23, 0)];

const V26_4_1_CREATIVE_MODE_TAB_TO_CLIENT: &[Range] = &[Range::new(0, 14, 0)];

const V26_4_1_CREATIVE_MODE_TAB_TO_REFERENCE: &[Range] = &[Range::new(0, 14, 0)];

const V26_4_1_CUSTOM_STAT_TO_CLIENT: &[Range] = &[Range::new(0, 78, 0)];

const V26_4_1_CUSTOM_STAT_TO_REFERENCE: &[Range] = &[Range::new(0, 78, 0)];

const V26_4_1_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_DATA_COMPONENT_TYPE_TO_CLIENT: &[Range] =
    &[Range::new(0, 45, 0), Range::new(45, 77, 1)];

const V26_4_1_DATA_COMPONENT_TYPE_TO_REFERENCE: &[Range] =
    &[Range::new(0, 45, 0), Range::new(46, 77, -1)];

const V26_4_1_DEBUG_SUBSCRIPTION_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_1_DEBUG_SUBSCRIPTION_TO_REFERENCE: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_1_DIALOG_ACTION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_1_DIALOG_ACTION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_1_DIALOG_BODY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_DIALOG_BODY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_DIALOG_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_1_DIALOG_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 31, 0)];

const V26_4_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 31, 0)];

const V26_4_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 16, 0)];

const V26_4_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE: &[Range] =
    &[Range::new(0, 16, 0)];

const V26_4_1_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_ENTITY_SUB_PREDICATE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 25, 0)];

const V26_4_1_ENTITY_SUB_PREDICATE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 25, 0)];

const V26_4_1_ENTITY_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 57, 0),
    Range::new(57, 12, 1),
    Range::new(69, 92, 2),
];

const V26_4_1_ENTITY_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 57, 0),
    Range::new(58, 12, -1),
    Range::new(71, 92, -2),
];

const V26_4_1_FLOAT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_1_FLOAT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_1_FLUID_TO_CLIENT: &[Range] = &[
    Range::new(0, 1, 0),
    Range::new(2, 1, -1),
    Range::new(4, 1, -2),
];

const V26_4_1_FLUID_TO_REFERENCE: &[Range] = &[
    Range::new(0, 1, 0),
    Range::new(1, 1, 1),
    Range::new(2, 1, 2),
];

const V26_4_1_GAME_EVENT_TO_CLIENT: &[Range] = &[Range::new(0, 61, 0)];

const V26_4_1_GAME_EVENT_TO_REFERENCE: &[Range] = &[Range::new(0, 61, 0)];

const V26_4_1_GAME_RULE_TO_CLIENT: &[Range] = &[Range::new(0, 59, 0)];

const V26_4_1_GAME_RULE_TO_REFERENCE: &[Range] = &[Range::new(0, 59, 0)];

const V26_4_1_HEIGHT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_HEIGHT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_INCOMING_RPC_METHODS_TO_CLIENT: &[Range] = &[Range::new(0, 69, 0)];

const V26_4_1_INCOMING_RPC_METHODS_TO_REFERENCE: &[Range] = &[Range::new(0, 69, 0)];

const V26_4_1_INPUT_CONTROL_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_1_INPUT_CONTROL_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_1_INT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_1_INT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_1_ITEM_TO_CLIENT: &[Range] = &[
    Range::new(0, 12, 0),
    Range::new(12, 401, 12),
    Range::new(413, 94, 16),
    Range::new(507, 91, 17),
    Range::new(598, 189, 22),
    Range::new(787, 346, 23),
    Range::new(1133, 193, 24),
    Range::new(1326, 142, 25),
    Range::new(1468, 103, 26),
    Range::new(1571, 87, 28),
];

const V26_4_1_ITEM_TO_REFERENCE: &[Range] = &[
    Range::new(0, 12, 0),
    Range::new(24, 401, -12),
    Range::new(429, 94, -16),
    Range::new(524, 91, -17),
    Range::new(620, 189, -22),
    Range::new(810, 346, -23),
    Range::new(1157, 193, -24),
    Range::new(1351, 142, -25),
    Range::new(1494, 103, -26),
    Range::new(1599, 87, -28),
];

const V26_4_1_LOOT_CONDITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 20, 0)];

const V26_4_1_LOOT_CONDITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 20, 0)];

const V26_4_1_LOOT_FUNCTION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 42, 0)];

const V26_4_1_LOOT_FUNCTION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 42, 0)];

const V26_4_1_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_LOOT_POOL_ENTRY_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_1_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_1_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_MAP_DECORATION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_1_MAP_DECORATION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_1_MEMORY_MODULE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 115, 0)];

const V26_4_1_MEMORY_MODULE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 115, 0)];

const V26_4_1_MENU_TO_CLIENT: &[Range] = &[Range::new(0, 8, 0), Range::new(8, 17, 1)];

const V26_4_1_MENU_TO_REFERENCE: &[Range] = &[Range::new(0, 8, 0), Range::new(9, 17, -1)];

const V26_4_1_MOB_EFFECT_TO_CLIENT: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_1_MOB_EFFECT_TO_REFERENCE: &[Range] = &[Range::new(0, 40, 0)];

const V26_4_1_NUMBER_FORMAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_NUMBER_FORMAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_OUTGOING_RPC_METHODS_TO_CLIENT: &[Range] = &[Range::new(0, 21, 0)];

const V26_4_1_OUTGOING_RPC_METHODS_TO_REFERENCE: &[Range] = &[Range::new(0, 21, 0)];

const V26_4_1_PARTICLE_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 31, 0),
    Range::new(31, 33, 1),
    Range::new(65, 63, 0),
];

const V26_4_1_PARTICLE_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 31, 0),
    Range::new(32, 33, -1),
    Range::new(65, 63, 0),
];

const V26_4_1_PERMISSION_CHECK_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_PERMISSION_CHECK_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_PERMISSION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_PERMISSION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_POINT_OF_INTEREST_TYPE_TO_CLIENT: &[Range] = &[
    Range::new(0, 19, 0),
    Range::new(19, 1, 1),
    Range::new(20, 1, -1),
];

const V26_4_1_POINT_OF_INTEREST_TYPE_TO_REFERENCE: &[Range] = &[
    Range::new(0, 19, 0),
    Range::new(19, 1, 1),
    Range::new(20, 1, -1),
];

const V26_4_1_POS_RULE_TEST_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_POS_RULE_TEST_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_POSITION_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_POSITION_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_POTION_TO_CLIENT: &[Range] = &[Range::new(0, 46, 0)];

const V26_4_1_POTION_TO_REFERENCE: &[Range] = &[Range::new(0, 46, 0)];

const V26_4_1_RECIPE_BOOK_CATEGORY_TO_CLIENT: &[Range] = &[Range::new(0, 13, 0)];

const V26_4_1_RECIPE_BOOK_CATEGORY_TO_REFERENCE: &[Range] = &[Range::new(0, 13, 0)];

const V26_4_1_RECIPE_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_1_RECIPE_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 5, 0)];

const V26_4_1_RECIPE_SERIALIZER_TO_CLIENT: &[Range] = &[Range::new(0, 22, 0)];

const V26_4_1_RECIPE_SERIALIZER_TO_REFERENCE: &[Range] = &[Range::new(0, 22, 0)];

const V26_4_1_RECIPE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_1_RECIPE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 8, 0)];

const V26_4_1_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_1_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE: &[Range] = &[Range::new(0, 4, 0)];

const V26_4_1_SENSOR_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 24, 0)];

const V26_4_1_SENSOR_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 24, 0)];

const V26_4_1_SLOT_DISPLAY_TO_CLIENT: &[Range] = &[Range::new(0, 11, 0)];

const V26_4_1_SLOT_DISPLAY_TO_REFERENCE: &[Range] = &[Range::new(0, 11, 0)];

const V26_4_1_SLOT_SOURCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_SLOT_SOURCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 6, 0)];

const V26_4_1_SOUND_EVENT_TO_CLIENT: &[Range] = &[
    Range::new(0, 29, 0),
    Range::new(29, 1, 1598),
    Range::new(30, 1, -1),
    Range::new(31, 1, 1600),
    Range::new(32, 1, 1598),
    Range::new(33, 1, 1596),
    Range::new(34, 1, -4),
    Range::new(35, 1, 1593),
    Range::new(36, 1, 1596),
    Range::new(37, 1, 1599),
    Range::new(38, 1, 1597),
    Range::new(39, 1, 1595),
    Range::new(40, 1, 1593),
    Range::new(41, 5, 1556),
    Range::new(46, 1, 1426),
    Range::new(47, 1, -16),
    Range::new(48, 1, 1428),
    Range::new(49, 1, 1426),
    Range::new(50, 1, -18),
    Range::new(51, 1, 1423),
    Range::new(52, 1, 1421),
    Range::new(53, 45, -20),
    Range::new(98, 1, 1599),
    Range::new(99, 1, 1602),
    Range::new(100, 1, 1600),
    Range::new(101, 1, 1598),
    Range::new(102, 1, 1596),
    Range::new(103, 1, 1644),
    Range::new(104, 1, 1647),
    Range::new(105, 1, 1645),
    Range::new(106, 1, 1643),
    Range::new(107, 1, 1641),
    Range::new(108, 9, -30),
    Range::new(117, 1, 1380),
    Range::new(118, 1, 1383),
    Range::new(119, 1, 1381),
    Range::new(120, 1, 1379),
    Range::new(121, 1, 1377),
    Range::new(122, 1, 1901),
    Range::new(123, 1, 1902),
    Range::new(124, 1, 1900),
    Range::new(125, 1, 1722),
    Range::new(126, 1, 1725),
    Range::new(127, 1, 1723),
    Range::new(128, 1, 1721),
    Range::new(129, 1, 1719),
    Range::new(130, 12, -43),
    Range::new(142, 5, 1415),
    Range::new(147, 22, -48),
    Range::new(169, 1, 1558),
    Range::new(170, 1, 1561),
    Range::new(171, 1, 1559),
    Range::new(172, 1, 1557),
    Range::new(173, 1, 1555),
    Range::new(174, 12, -53),
    Range::new(186, 1, 1401),
    Range::new(187, 1, 1404),
    Range::new(188, 1, 1402),
    Range::new(189, 1, 1400),
    Range::new(190, 1, 1398),
    Range::new(191, 31, -58),
    Range::new(222, 1, 339),
    Range::new(223, 18, -59),
    Range::new(241, 2, 1806),
    Range::new(243, 1, -61),
    Range::new(244, 5, 1408),
    Range::new(249, 24, -66),
    Range::new(273, 1, 1349),
    Range::new(274, 1, -67),
    Range::new(275, 1, 1351),
    Range::new(276, 1, 1349),
    Range::new(277, 1, 1347),
    Range::new(278, 1, 1345),
    Range::new(279, 2, -71),
    Range::new(281, 2, -69),
    Range::new(283, 1, -73),
    Range::new(284, 1, -70),
    Range::new(285, 1, -74),
    Range::new(286, 20, -71),
    Range::new(306, 1, 1381),
    Range::new(307, 1, 1384),
    Range::new(308, 1, 1382),
    Range::new(309, 1, 1380),
    Range::new(310, 1, 1378),
    Range::new(311, 1, -76),
    Range::new(312, 1, 1295),
    Range::new(313, 1, 1298),
    Range::new(314, 1, 1296),
    Range::new(315, 1, 1294),
    Range::new(316, 1, 1292),
    Range::new(317, 1, 1540),
    Range::new(318, 1, 1543),
    Range::new(319, 1, 1541),
    Range::new(320, 1, 1539),
    Range::new(321, 1, 1537),
    Range::new(322, 1, 1540),
    Range::new(323, 1, 1543),
    Range::new(324, 1, 1541),
    Range::new(325, 1, 1539),
    Range::new(326, 1, 1537),
    Range::new(327, 1, 1540),
    Range::new(328, 1, 1543),
    Range::new(329, 1, 1541),
    Range::new(330, 1, 1539),
    Range::new(331, 1, 1537),
    Range::new(332, 1, 1541),
    Range::new(333, 1, 1539),
    Range::new(334, 1, 1542),
    Range::new(335, 1, 1540),
    Range::new(336, 1, 1538),
    Range::new(337, 13, -101),
    Range::new(350, 1, -100),
    Range::new(351, 1, -99),
    Range::new(352, 1, -103),
    Range::new(353, 1, -102),
    Range::new(354, 1, -97),
    Range::new(355, 4, -102),
    Range::new(359, 3, -101),
    Range::new(362, 1, 1515),
    Range::new(363, 1, 1518),
    Range::new(364, 1, 1516),
    Range::new(365, 2, -103),
    Range::new(367, 1, 1511),
    Range::new(368, 2, -104),
    Range::new(370, 1, 1509),
    Range::new(371, 3, -105),
    Range::new(374, 5, 1558),
    Range::new(379, 14, -110),
    Range::new(393, 5, 1279),
    Range::new(398, 2, -115),
    Range::new(400, 5, 1267),
    Range::new(405, 25, -120),
    Range::new(430, 1, 1252),
    Range::new(431, 2, 1253),
    Range::new(433, 1, 1250),
    Range::new(434, 1, 1252),
    Range::new(435, 2, -125),
    Range::new(437, 5, 1240),
    Range::new(442, 2, -130),
    Range::new(444, 1, 1048),
    Range::new(445, 1, 1051),
    Range::new(446, 1, 1049),
    Range::new(447, 1, 1047),
    Range::new(448, 1, 1045),
    Range::new(449, 22, -135),
    Range::new(471, 1, 1451),
    Range::new(472, 1, 1454),
    Range::new(473, 1, 1452),
    Range::new(474, 1, -138),
    Range::new(475, 1, 1449),
    Range::new(476, 1, 1447),
    Range::new(477, 20, -140),
    Range::new(497, 1, 1400),
    Range::new(498, 1, 1403),
    Range::new(499, 1, 1401),
    Range::new(500, 2, -143),
    Range::new(502, 2, 1396),
    Range::new(504, 1, -145),
    Range::new(505, 1, 1277),
    Range::new(506, 1, 1280),
    Range::new(507, 1, 1278),
    Range::new(508, 1, 1276),
    Range::new(509, 1, 1274),
    Range::new(510, 1, 1267),
    Range::new(511, 1, 1270),
    Range::new(512, 1, 1268),
    Range::new(513, 1, 1266),
    Range::new(514, 1, 1264),
    Range::new(515, 1, 1272),
    Range::new(516, 1, 1275),
    Range::new(517, 1, 1273),
    Range::new(518, 1, 1271),
    Range::new(519, 1, 1269),
    Range::new(520, 20, -160),
    Range::new(540, 3, 1498),
    Range::new(543, 5, -163),
    Range::new(548, 5, 1109),
    Range::new(553, 1, -168),
    Range::new(554, 5, 1108),
    Range::new(559, 9, -173),
    Range::new(568, 79, -172),
    Range::new(647, 1, 1055),
    Range::new(648, 1, 1058),
    Range::new(649, 1, 1056),
    Range::new(650, 1, 1054),
    Range::new(651, 1, 1052),
    Range::new(652, 11, -177),
    Range::new(663, 10, 1224),
    Range::new(673, 1, 1124),
    Range::new(674, 1, 1127),
    Range::new(675, 1, 1125),
    Range::new(676, 1, 1123),
    Range::new(677, 1, 1121),
    Range::new(678, 1, 1125),
    Range::new(679, 1, 1123),
    Range::new(680, 1, 1126),
    Range::new(681, 1, -195),
    Range::new(682, 1, 1123),
    Range::new(683, 1, 1121),
    Range::new(684, 8, -197),
    Range::new(692, 5, 840),
    Range::new(697, 22, -202),
    Range::new(719, 1, 898),
    Range::new(720, 1, 901),
    Range::new(721, 1, 899),
    Range::new(722, 1, 897),
    Range::new(723, 1, 895),
    Range::new(724, 1, 718),
    Range::new(725, 1, 721),
    Range::new(726, 1, 719),
    Range::new(727, 1, 717),
    Range::new(728, 1, 715),
    Range::new(729, 30, -212),
    Range::new(759, 1, 668),
    Range::new(760, 1, 671),
    Range::new(761, 1, 669),
    Range::new(762, 1, 667),
    Range::new(763, 1, 665),
    Range::new(764, 1, 658),
    Range::new(765, 1, 661),
    Range::new(766, 1, 659),
    Range::new(767, 1, 657),
    Range::new(768, 1, 655),
    Range::new(769, 10, -222),
    Range::new(779, 1, 963),
    Range::new(780, 1, 966),
    Range::new(781, 1, 964),
    Range::new(782, 1, 962),
    Range::new(783, 1, 960),
    Range::new(784, 1, 1049),
    Range::new(785, 1, 1047),
    Range::new(786, 1, 1050),
    Range::new(787, 1, 1048),
    Range::new(788, 1, 1046),
    Range::new(789, 4, -232),
    Range::new(793, 1, 1134),
    Range::new(794, 1, 1137),
    Range::new(795, 1, 1135),
    Range::new(796, 1, 1133),
    Range::new(797, 1, 1131),
    Range::new(798, 1, 1040),
    Range::new(799, 1, 1038),
    Range::new(800, 1, 1041),
    Range::new(801, 1, 1039),
    Range::new(802, 1, 1037),
    Range::new(803, 1, 1040),
    Range::new(804, 1, 1038),
    Range::new(805, 1, 1041),
    Range::new(806, 1, 1039),
    Range::new(807, 1, 1037),
    Range::new(808, 5, 1094),
    Range::new(813, 24, -251),
    Range::new(837, 1, 645),
    Range::new(838, 1, 648),
    Range::new(839, 1, 646),
    Range::new(840, 1, 644),
    Range::new(841, 1, -255),
    Range::new(842, 1, 641),
    Range::new(843, 51, -256),
    Range::new(894, 5, 1053),
    Range::new(899, 17, -261),
    Range::new(916, 1, 551),
    Range::new(917, 1, 554),
    Range::new(918, 1, 552),
    Range::new(919, 1, 550),
    Range::new(920, 1, 548),
    Range::new(921, 1, 591),
    Range::new(922, 1, 594),
    Range::new(923, 1, 592),
    Range::new(924, 1, 590),
    Range::new(925, 1, 588),
    Range::new(926, 2, 1106),
    Range::new(928, 3, -273),
    Range::new(931, 5, 786),
    Range::new(936, 18, -278),
    Range::new(954, 5, 648),
    Range::new(959, 13, -283),
    Range::new(972, 1, 835),
    Range::new(973, 1, 838),
    Range::new(974, 1, 836),
    Range::new(975, 1, 834),
    Range::new(976, 1, 832),
    Range::new(977, 2, 1053),
    Range::new(979, 1, 458),
    Range::new(980, 1, 461),
    Range::new(981, 1, 459),
    Range::new(982, 1, 457),
    Range::new(983, 2, -294),
    Range::new(985, 1, 453),
    Range::new(986, 8, -295),
    Range::new(994, 1, 713),
    Range::new(995, 1, 716),
    Range::new(996, 1, 714),
    Range::new(997, 1, 712),
    Range::new(998, 1, 710),
    Range::new(999, 1, 713),
    Range::new(1000, 1, 716),
    Range::new(1001, 1, 714),
    Range::new(1002, 1, 712),
    Range::new(1003, 1, 710),
    Range::new(1004, 1, 718),
    Range::new(1005, 1, 721),
    Range::new(1006, 1, 719),
    Range::new(1007, 1, 717),
    Range::new(1008, 1, 715),
    Range::new(1009, 1, 808),
    Range::new(1010, 1, 811),
    Range::new(1011, 1, 809),
    Range::new(1012, 1, 807),
    Range::new(1013, 1, 805),
    Range::new(1014, 1, 808),
    Range::new(1015, 1, 811),
    Range::new(1016, 1, 809),
    Range::new(1017, 1, 807),
    Range::new(1018, 1, 805),
    Range::new(1019, 1, 793),
    Range::new(1020, 1, 796),
    Range::new(1021, 1, 794),
    Range::new(1022, 1, 792),
    Range::new(1023, 1, 790),
    Range::new(1024, 17, -325),
    Range::new(1041, 56, -324),
    Range::new(1097, 5, 475),
    Range::new(1102, 2, -329),
    Range::new(1104, 1, 748),
    Range::new(1105, 1, 751),
    Range::new(1106, 1, 749),
    Range::new(1107, 1, 747),
    Range::new(1108, 1, 745),
    Range::new(1109, 10, -334),
    Range::new(1120, 1, 707),
    Range::new(1121, 1, 710),
    Range::new(1122, 1, 708),
    Range::new(1123, 1, 706),
    Range::new(1124, 1, 704),
    Range::new(1125, 10, 392),
    Range::new(1135, 5, 442),
    Range::new(1140, 5, 387),
    Range::new(1145, 5, 397),
    Range::new(1150, 5, 412),
    Range::new(1155, 5, 437),
    Range::new(1160, 5, 407),
    Range::new(1165, 64, -380),
    Range::new(1229, 38, -379),
    Range::new(1267, 1, -376),
    Range::new(1268, 1, -380),
    Range::new(1269, 1, -377),
    Range::new(1270, 2, -381),
    Range::new(1272, 61, -379),
    Range::new(1333, 1, 459),
    Range::new(1334, 1, 462),
    Range::new(1335, 1, 460),
    Range::new(1336, 1, 458),
    Range::new(1337, 1, 456),
    Range::new(1338, 3, -384),
    Range::new(1341, 1, 121),
    Range::new(1342, 1, 124),
    Range::new(1343, 1, 122),
    Range::new(1344, 1, 120),
    Range::new(1345, 1, 118),
    Range::new(1346, 21, -389),
    Range::new(1367, 1, 245),
    Range::new(1368, 1, 248),
    Range::new(1369, 1, 246),
    Range::new(1370, 1, 244),
    Range::new(1371, 1, 242),
    Range::new(1372, 1, 210),
    Range::new(1373, 1, 213),
    Range::new(1374, 1, 211),
    Range::new(1375, 1, 209),
    Range::new(1376, 1, 207),
    Range::new(1377, 1, -399),
    Range::new(1378, 1, 656),
    Range::new(1379, 1, 658),
    Range::new(1380, 1, 656),
    Range::new(1381, 1, 654),
    Range::new(1382, 1, 560),
    Range::new(1383, 1, 563),
    Range::new(1384, 1, 561),
    Range::new(1385, 1, 559),
    Range::new(1386, 1, 557),
    Range::new(1387, 4, -408),
    Range::new(1391, 1, 346),
    Range::new(1392, 1, 349),
    Range::new(1393, 1, 347),
    Range::new(1394, 1, 345),
    Range::new(1395, 1, 343),
    Range::new(1396, 4, -413),
    Range::new(1400, 1, 52),
    Range::new(1401, 1, 55),
    Range::new(1402, 1, 53),
    Range::new(1403, 1, 51),
    Range::new(1404, 1, 49),
    Range::new(1405, 1, -418),
    Range::new(1406, 1, 96),
    Range::new(1407, 1, 99),
    Range::new(1408, 1, 97),
    Range::new(1409, 1, 95),
    Range::new(1410, 1, 93),
    Range::new(1411, 2, -423),
    Range::new(1413, 1, 349),
    Range::new(1414, 1, 352),
    Range::new(1415, 1, 350),
    Range::new(1416, 1, 348),
    Range::new(1417, 1, 346),
    Range::new(1418, 1, -428),
    Range::new(1419, 1, 338),
    Range::new(1420, 1, 341),
    Range::new(1421, 1, 339),
    Range::new(1422, 1, 337),
    Range::new(1423, 1, 335),
    Range::new(1424, 2, -433),
    Range::new(1426, 1, 326),
    Range::new(1427, 1, 329),
    Range::new(1428, 1, 327),
    Range::new(1429, 1, 325),
    Range::new(1430, 1, 323),
    Range::new(1431, 1, 341),
    Range::new(1432, 1, 344),
    Range::new(1433, 1, 342),
    Range::new(1434, 1, 340),
    Range::new(1435, 1, -442),
    Range::new(1436, 1, 337),
    Range::new(1437, 1, 330),
    Range::new(1438, 1, 333),
    Range::new(1439, 1, 331),
    Range::new(1440, 1, 329),
    Range::new(1441, 1, 327),
    Range::new(1442, 7, -448),
    Range::new(1449, 1, 433),
    Range::new(1450, 1, -449),
    Range::new(1451, 1, 435),
    Range::new(1452, 1, 433),
    Range::new(1453, 1, -451),
    Range::new(1454, 1, 430),
    Range::new(1455, 2, -452),
    Range::new(1457, 1, 426),
    Range::new(1458, 3, -453),
    Range::new(1461, 5, 76),
    Range::new(1466, 36, -458),
    Range::new(1502, 1, -25),
    Range::new(1503, 1, -22),
    Range::new(1504, 1, -24),
    Range::new(1505, 1, -26),
    Range::new(1506, 1, -28),
    Range::new(1507, 2, 521),
    Range::new(1509, 1, 223),
    Range::new(1510, 1, 226),
    Range::new(1511, 1, 224),
    Range::new(1512, 1, 222),
    Range::new(1513, 1, 220),
    Range::new(1514, 10, 33),
    Range::new(1524, 1, -480),
    Range::new(1525, 1, 412),
    Range::new(1526, 1, 415),
    Range::new(1527, 1, 413),
    Range::new(1528, 1, 411),
    Range::new(1529, 1, 409),
    Range::new(1530, 6, -485),
    Range::new(1536, 1, 156),
    Range::new(1537, 1, 159),
    Range::new(1538, 1, 157),
    Range::new(1539, 1, 155),
    Range::new(1540, 1, 153),
    Range::new(1541, 31, -490),
    Range::new(1572, 1, -115),
    Range::new(1573, 1, -112),
    Range::new(1574, 5, -492),
    Range::new(1579, 1, -119),
    Range::new(1580, 1, -121),
    Range::new(1581, 1, -123),
    Range::new(1582, 6, -495),
    Range::new(1588, 1, 319),
    Range::new(1589, 1, 322),
    Range::new(1590, 1, 320),
    Range::new(1591, 1, 318),
    Range::new(1592, 1, 316),
    Range::new(1593, 7, -500),
    Range::new(1600, 1, -168),
    Range::new(1601, 2, -501),
    Range::new(1603, 1, -167),
    Range::new(1604, 1, -169),
    Range::new(1605, 1, -171),
    Range::new(1606, 2, -504),
    Range::new(1608, 1, -175),
    Range::new(1609, 4, -505),
    Range::new(1613, 5, 349),
    Range::new(1618, 1, -510),
    Range::new(1619, 2, 407),
    Range::new(1621, 24, -512),
    Range::new(1645, 6, -8),
    Range::new(1651, 1, -5),
    Range::new(1652, 1, -7),
    Range::new(1653, 1, -9),
    Range::new(1654, 1, -11),
    Range::new(1655, 1, -8),
    Range::new(1656, 1, -5),
    Range::new(1657, 1, -7),
    Range::new(1658, 1, -9),
    Range::new(1659, 1, -11),
    Range::new(1660, 23, -527),
    Range::new(1683, 1, 234),
    Range::new(1684, 4, -528),
    Range::new(1688, 1, 233),
    Range::new(1689, 1, 231),
    Range::new(1690, 3, -530),
    Range::new(1693, 1, 226),
    Range::new(1694, 1, 224),
    Range::new(1695, 28, -532),
    Range::new(1723, 1, -216),
    Range::new(1724, 1, -213),
    Range::new(1725, 1, -215),
    Range::new(1726, 1, -217),
    Range::new(1727, 1, -219),
    Range::new(1728, 1, 294),
    Range::new(1729, 36, -538),
    Range::new(1765, 1, -278),
    Range::new(1766, 1, -275),
    Range::new(1767, 1, -277),
    Range::new(1768, 1, -279),
    Range::new(1769, 1, -281),
    Range::new(1770, 1, 142),
    Range::new(1771, 1, -544),
    Range::new(1772, 1, 144),
    Range::new(1773, 1, 142),
    Range::new(1774, 1, 140),
    Range::new(1775, 1, 138),
    Range::new(1776, 19, -548),
    Range::new(1795, 1, -543),
    Range::new(1796, 3, -549),
    Range::new(1799, 4, -546),
    Range::new(1803, 2, -553),
    Range::new(1805, 1, -547),
    Range::new(1806, 1, -549),
    Range::new(1807, 50, -548),
    Range::new(1857, 1, -440),
    Range::new(1858, 1, -437),
    Range::new(1859, 1, -439),
    Range::new(1860, 1, -441),
    Range::new(1861, 1, -443),
    Range::new(1862, 1, -415),
    Range::new(1863, 1, -412),
    Range::new(1864, 1, -414),
    Range::new(1865, 1, -416),
    Range::new(1866, 1, -418),
    Range::new(1867, 31, -558),
    Range::new(1898, 18, -557),
    Range::new(1916, 10, 36),
    Range::new(1926, 4, -567),
    Range::new(1930, 5, 37),
    Range::new(1935, 37, -572),
    Range::new(1972, 1, 69),
    Range::new(1973, 1, 71),
    Range::new(1974, 1, 69),
    Range::new(1975, 1, 67),
    Range::new(1976, 1, -576),
    Range::new(1977, 1, -5),
    Range::new(1978, 2, -3),
    Range::new(1980, 1, -6),
    Range::new(1981, 1, -8),
    Range::new(1982, 1, -581),
    Range::new(1983, 1, -6),
    Range::new(1984, 1, -582),
    Range::new(1985, 4, -7),
    Range::new(1989, 2, 56),
];

const V26_4_1_SOUND_EVENT_TO_REFERENCE: &[Range] = &[
    Range::new(0, 29, 0),
    Range::new(29, 1, 1),
    Range::new(30, 1, 4),
    Range::new(31, 1, 16),
    Range::new(32, 1, 18),
    Range::new(33, 45, 20),
    Range::new(78, 9, 30),
    Range::new(87, 12, 43),
    Range::new(99, 22, 48),
    Range::new(121, 12, 53),
    Range::new(133, 31, 58),
    Range::new(164, 18, 59),
    Range::new(182, 1, 61),
    Range::new(183, 24, 66),
    Range::new(207, 1, 67),
    Range::new(208, 2, 71),
    Range::new(210, 1, 73),
    Range::new(211, 1, 74),
    Range::new(212, 2, 69),
    Range::new(214, 1, 70),
    Range::new(215, 20, 71),
    Range::new(235, 1, 76),
    Range::new(236, 13, 101),
    Range::new(249, 1, 103),
    Range::new(250, 1, 100),
    Range::new(251, 1, 102),
    Range::new(252, 1, 99),
    Range::new(253, 4, 102),
    Range::new(257, 1, 97),
    Range::new(258, 3, 101),
    Range::new(262, 2, 103),
    Range::new(264, 2, 104),
    Range::new(266, 3, 105),
    Range::new(269, 14, 110),
    Range::new(283, 2, 115),
    Range::new(285, 25, 120),
    Range::new(310, 2, 125),
    Range::new(312, 2, 130),
    Range::new(314, 22, 135),
    Range::new(336, 1, 138),
    Range::new(337, 20, 140),
    Range::new(357, 2, 143),
    Range::new(359, 1, 145),
    Range::new(360, 20, 160),
    Range::new(380, 5, 163),
    Range::new(385, 1, 168),
    Range::new(386, 9, 173),
    Range::new(396, 79, 172),
    Range::new(475, 11, 177),
    Range::new(486, 1, 195),
    Range::new(487, 8, 197),
    Range::new(495, 22, 202),
    Range::new(517, 30, 212),
    Range::new(547, 10, 222),
    Range::new(557, 4, 232),
    Range::new(561, 1, -339),
    Range::new(562, 24, 251),
    Range::new(586, 1, 255),
    Range::new(587, 51, 256),
    Range::new(638, 17, 261),
    Range::new(655, 3, 273),
    Range::new(658, 18, 278),
    Range::new(676, 13, 283),
    Range::new(689, 2, 294),
    Range::new(691, 8, 295),
    Range::new(699, 17, 325),
    Range::new(717, 56, 324),
    Range::new(773, 2, 329),
    Range::new(775, 10, 334),
    Range::new(785, 64, 380),
    Range::new(850, 38, 379),
    Range::new(888, 1, 380),
    Range::new(889, 2, 381),
    Range::new(891, 1, 376),
    Range::new(892, 1, 377),
    Range::new(893, 61, 379),
    Range::new(954, 3, 384),
    Range::new(957, 21, 389),
    Range::new(978, 1, 399),
    Range::new(979, 4, 408),
    Range::new(983, 4, 413),
    Range::new(987, 1, 418),
    Range::new(988, 2, 423),
    Range::new(990, 1, 428),
    Range::new(991, 2, 433),
    Range::new(993, 1, 442),
    Range::new(994, 7, 448),
    Range::new(1001, 1, 449),
    Range::new(1002, 1, 451),
    Range::new(1003, 2, 452),
    Range::new(1005, 3, 453),
    Range::new(1008, 36, 458),
    Range::new(1044, 1, 480),
    Range::new(1045, 6, 485),
    Range::new(1051, 31, 490),
    Range::new(1082, 5, 492),
    Range::new(1087, 6, 495),
    Range::new(1093, 7, 500),
    Range::new(1100, 2, 501),
    Range::new(1102, 2, 504),
    Range::new(1104, 4, 505),
    Range::new(1108, 1, 510),
    Range::new(1109, 24, 512),
    Range::new(1133, 23, 527),
    Range::new(1156, 4, 528),
    Range::new(1160, 3, 530),
    Range::new(1163, 28, 532),
    Range::new(1191, 36, 538),
    Range::new(1227, 1, 544),
    Range::new(1228, 19, 548),
    Range::new(1247, 3, 549),
    Range::new(1250, 2, 553),
    Range::new(1252, 1, 543),
    Range::new(1253, 4, 546),
    Range::new(1257, 1, 549),
    Range::new(1258, 1, 547),
    Range::new(1259, 50, 548),
    Range::new(1309, 31, 558),
    Range::new(1341, 18, 557),
    Range::new(1359, 4, 567),
    Range::new(1363, 37, 572),
    Range::new(1400, 1, 576),
    Range::new(1401, 1, 581),
    Range::new(1402, 1, 582),
    Range::new(1417, 1, 440),
    Range::new(1418, 1, 443),
    Range::new(1419, 1, 441),
    Range::new(1420, 1, 439),
    Range::new(1421, 1, 437),
    Range::new(1422, 1, -658),
    Range::new(1423, 1, -655),
    Range::new(1424, 1, -657),
    Range::new(1425, 1, -659),
    Range::new(1426, 1, -661),
    Range::new(1427, 1, -668),
    Range::new(1428, 1, -665),
    Range::new(1429, 1, -667),
    Range::new(1430, 1, -669),
    Range::new(1431, 1, -671),
    Range::new(1432, 1, 168),
    Range::new(1433, 1, 175),
    Range::new(1434, 1, 171),
    Range::new(1435, 1, 169),
    Range::new(1436, 1, 167),
    Range::new(1437, 1, -458),
    Range::new(1438, 1, -453),
    Range::new(1439, 1, -457),
    Range::new(1440, 1, -459),
    Range::new(1441, 1, -461),
    Range::new(1442, 1, -718),
    Range::new(1443, 1, -715),
    Range::new(1444, 1, -717),
    Range::new(1445, 1, -719),
    Range::new(1446, 1, -721),
    Range::new(1447, 1, 415),
    Range::new(1448, 1, 418),
    Range::new(1449, 1, 416),
    Range::new(1450, 1, 414),
    Range::new(1451, 1, 412),
    Range::new(1452, 1, -52),
    Range::new(1453, 1, -49),
    Range::new(1454, 1, -51),
    Range::new(1455, 1, -53),
    Range::new(1456, 1, -55),
    Range::new(1457, 1, 115),
    Range::new(1458, 1, 123),
    Range::new(1459, 1, 121),
    Range::new(1460, 1, 119),
    Range::new(1461, 1, 112),
    Range::new(1462, 1, -121),
    Range::new(1463, 1, -118),
    Range::new(1464, 1, -120),
    Range::new(1465, 1, -122),
    Range::new(1466, 1, -124),
    Range::new(1467, 1, -551),
    Range::new(1468, 1, -548),
    Range::new(1469, 1, -550),
    Range::new(1470, 1, -552),
    Range::new(1471, 1, -554),
    Range::new(1472, 1, -1426),
    Range::new(1473, 1, -1421),
    Range::new(1474, 1, -1423),
    Range::new(1475, 1, -1426),
    Range::new(1476, 1, -1428),
    Range::new(1477, 1, 25),
    Range::new(1478, 1, 28),
    Range::new(1479, 1, 26),
    Range::new(1480, 1, 24),
    Range::new(1481, 1, 22),
    Range::new(1482, 1, -645),
    Range::new(1483, 1, -641),
    Range::new(1484, 1, -644),
    Range::new(1485, 1, -646),
    Range::new(1486, 1, -648),
    Range::new(1487, 1, 278),
    Range::new(1488, 1, 281),
    Range::new(1489, 1, 279),
    Range::new(1490, 1, 277),
    Range::new(1491, 1, 275),
    Range::new(1492, 1, -1048),
    Range::new(1493, 1, -1045),
    Range::new(1494, 1, -1047),
    Range::new(1495, 1, -1049),
    Range::new(1496, 1, -1051),
    Range::new(1497, 1, -1380),
    Range::new(1498, 1, -1377),
    Range::new(1499, 1, -1379),
    Range::new(1500, 1, -1381),
    Range::new(1501, 1, -1383),
    Range::new(1502, 1, -96),
    Range::new(1503, 1, -93),
    Range::new(1504, 1, -95),
    Range::new(1505, 1, -97),
    Range::new(1506, 1, -99),
    Range::new(1507, 1, 216),
    Range::new(1508, 1, 219),
    Range::new(1509, 1, 217),
    Range::new(1510, 1, 215),
    Range::new(1511, 1, 213),
    Range::new(1512, 1, -591),
    Range::new(1513, 1, -588),
    Range::new(1514, 1, -590),
    Range::new(1515, 1, -592),
    Range::new(1516, 1, -594),
    Range::new(1517, 10, -392),
    Range::new(1527, 5, -387),
    Range::new(1532, 5, -840),
    Range::new(1537, 5, -76),
    Range::new(1542, 5, -397),
    Range::new(1547, 10, -33),
    Range::new(1557, 5, -1415),
    Range::new(1562, 5, -412),
    Range::new(1567, 5, -407),
    Range::new(1572, 5, -475),
    Range::new(1577, 5, -442),
    Range::new(1582, 1, -210),
    Range::new(1583, 1, -207),
    Range::new(1584, 1, -209),
    Range::new(1585, 1, -211),
    Range::new(1586, 1, -213),
    Range::new(1587, 1, -1401),
    Range::new(1588, 1, -1398),
    Range::new(1589, 1, -1400),
    Range::new(1590, 1, -1402),
    Range::new(1591, 1, -1404),
    Range::new(1592, 5, -437),
    Range::new(1597, 5, -1556),
    Range::new(1602, 5, -648),
    Range::new(1607, 1, -1295),
    Range::new(1608, 1, -1292),
    Range::new(1609, 1, -1294),
    Range::new(1610, 1, -1296),
    Range::new(1611, 1, -1298),
    Range::new(1612, 1, -245),
    Range::new(1613, 1, -242),
    Range::new(1614, 1, -244),
    Range::new(1615, 1, -246),
    Range::new(1616, 1, -248),
    Range::new(1617, 1, -898),
    Range::new(1618, 1, -895),
    Range::new(1619, 1, -897),
    Range::new(1620, 1, -899),
    Range::new(1621, 1, -901),
    Range::new(1622, 1, -1349),
    Range::new(1623, 1, -1345),
    Range::new(1624, 1, -1347),
    Range::new(1625, 1, -1349),
    Range::new(1626, 1, -1351),
    Range::new(1627, 1, -1598),
    Range::new(1628, 1, -1593),
    Range::new(1629, 1, -1596),
    Range::new(1630, 1, -1598),
    Range::new(1631, 1, -1600),
    Range::new(1632, 1, -1596),
    Range::new(1633, 1, -1593),
    Range::new(1634, 1, -1595),
    Range::new(1635, 1, -1597),
    Range::new(1636, 1, -1599),
    Range::new(1637, 6, 8),
    Range::new(1643, 1, 11),
    Range::new(1644, 1, 9),
    Range::new(1645, 1, 7),
    Range::new(1646, 1, 5),
    Range::new(1647, 1, 8),
    Range::new(1648, 1, 11),
    Range::new(1649, 1, 9),
    Range::new(1650, 1, 7),
    Range::new(1651, 1, 5),
    Range::new(1652, 5, -1408),
    Range::new(1657, 5, -1109),
    Range::new(1662, 5, -1108),
    Range::new(1667, 5, -1267),
    Range::new(1672, 5, -1279),
    Range::new(1677, 5, -1240),
    Range::new(1682, 1, -1252),
    Range::new(1683, 1, -1250),
    Range::new(1684, 2, -1253),
    Range::new(1686, 1, -1252),
    Range::new(1687, 1, -1381),
    Range::new(1688, 1, -1378),
    Range::new(1689, 1, -1380),
    Range::new(1690, 1, -1382),
    Range::new(1691, 1, -1384),
    Range::new(1692, 1, -156),
    Range::new(1693, 1, -153),
    Range::new(1694, 1, -155),
    Range::new(1695, 1, -157),
    Range::new(1696, 1, -159),
    Range::new(1697, 1, -1599),
    Range::new(1698, 1, -1596),
    Range::new(1699, 1, -1598),
    Range::new(1700, 1, -1600),
    Range::new(1701, 1, -1602),
    Range::new(1702, 1, -1055),
    Range::new(1703, 1, -1052),
    Range::new(1704, 1, -1054),
    Range::new(1705, 1, -1056),
    Range::new(1706, 1, -1058),
    Range::new(1707, 1, -713),
    Range::new(1708, 1, -710),
    Range::new(1709, 1, -712),
    Range::new(1710, 1, -714),
    Range::new(1711, 1, -716),
    Range::new(1712, 1, -713),
    Range::new(1713, 1, -710),
    Range::new(1714, 1, -712),
    Range::new(1715, 1, -714),
    Range::new(1716, 1, -716),
    Range::new(1717, 5, -786),
    Range::new(1722, 1, -718),
    Range::new(1723, 1, -715),
    Range::new(1724, 1, -717),
    Range::new(1725, 1, -719),
    Range::new(1726, 1, -721),
    Range::new(1727, 1, -1558),
    Range::new(1728, 1, -1555),
    Range::new(1729, 1, -1557),
    Range::new(1730, 1, -1559),
    Range::new(1731, 1, -1561),
    Range::new(1732, 1, -223),
    Range::new(1733, 1, -220),
    Range::new(1734, 1, -222),
    Range::new(1735, 1, -224),
    Range::new(1736, 1, -226),
    Range::new(1737, 1, -346),
    Range::new(1738, 1, -343),
    Range::new(1739, 1, -345),
    Range::new(1740, 1, -347),
    Range::new(1741, 1, -349),
    Range::new(1742, 1, -963),
    Range::new(1743, 1, -960),
    Range::new(1744, 1, -962),
    Range::new(1745, 1, -964),
    Range::new(1746, 1, -966),
    Range::new(1747, 1, -1644),
    Range::new(1748, 1, -1641),
    Range::new(1749, 1, -1643),
    Range::new(1750, 1, -1645),
    Range::new(1751, 1, -1647),
    Range::new(1752, 1, -326),
    Range::new(1753, 1, -323),
    Range::new(1754, 1, -325),
    Range::new(1755, 1, -327),
    Range::new(1756, 1, -329),
    Range::new(1757, 1, -338),
    Range::new(1758, 1, -335),
    Range::new(1759, 1, -337),
    Range::new(1760, 1, -339),
    Range::new(1761, 1, -341),
    Range::new(1762, 1, -349),
    Range::new(1763, 1, -346),
    Range::new(1764, 1, -348),
    Range::new(1765, 1, -350),
    Range::new(1766, 1, -352),
    Range::new(1767, 1, -330),
    Range::new(1768, 1, -327),
    Range::new(1769, 1, -329),
    Range::new(1770, 1, -331),
    Range::new(1771, 1, -333),
    Range::new(1772, 1, -341),
    Range::new(1773, 1, -337),
    Range::new(1774, 1, -340),
    Range::new(1775, 1, -342),
    Range::new(1776, 1, -344),
    Range::new(1777, 1, -1267),
    Range::new(1778, 1, -1264),
    Range::new(1779, 1, -1266),
    Range::new(1780, 1, -1268),
    Range::new(1781, 1, -1270),
    Range::new(1782, 1, -1277),
    Range::new(1783, 1, -1274),
    Range::new(1784, 1, -1276),
    Range::new(1785, 1, -1278),
    Range::new(1786, 1, -1280),
    Range::new(1787, 1, -1272),
    Range::new(1788, 1, -1269),
    Range::new(1789, 1, -1271),
    Range::new(1790, 1, -1273),
    Range::new(1791, 1, -1275),
    Range::new(1792, 1, -459),
    Range::new(1793, 1, -456),
    Range::new(1794, 1, -458),
    Range::new(1795, 1, -460),
    Range::new(1796, 1, -462),
    Range::new(1797, 1, -1124),
    Range::new(1798, 1, -1121),
    Range::new(1799, 1, -1123),
    Range::new(1800, 1, -1125),
    Range::new(1801, 1, -1127),
    Range::new(1802, 1, -1123),
    Range::new(1803, 1, -1125),
    Range::new(1804, 1, -1121),
    Range::new(1805, 1, -1123),
    Range::new(1806, 1, -1126),
    Range::new(1807, 1, -835),
    Range::new(1808, 1, -832),
    Range::new(1809, 1, -834),
    Range::new(1810, 1, -836),
    Range::new(1811, 1, -838),
    Range::new(1812, 1, -793),
    Range::new(1813, 1, -790),
    Range::new(1814, 1, -792),
    Range::new(1815, 1, -794),
    Range::new(1816, 1, -796),
    Range::new(1817, 1, -808),
    Range::new(1818, 1, -805),
    Range::new(1819, 1, -807),
    Range::new(1820, 1, -809),
    Range::new(1821, 1, -811),
    Range::new(1822, 1, -808),
    Range::new(1823, 1, -805),
    Range::new(1824, 1, -807),
    Range::new(1825, 1, -809),
    Range::new(1826, 1, -811),
    Range::new(1827, 1, -707),
    Range::new(1828, 1, -704),
    Range::new(1829, 1, -706),
    Range::new(1830, 1, -708),
    Range::new(1831, 1, -710),
    Range::new(1832, 1, -1047),
    Range::new(1833, 1, -1049),
    Range::new(1834, 1, -1046),
    Range::new(1835, 1, -1048),
    Range::new(1836, 1, -1050),
    Range::new(1837, 1, -1038),
    Range::new(1838, 1, -1040),
    Range::new(1839, 1, -1037),
    Range::new(1840, 1, -1039),
    Range::new(1841, 1, -1041),
    Range::new(1842, 1, -1038),
    Range::new(1843, 1, -1040),
    Range::new(1844, 1, -1037),
    Range::new(1845, 1, -1039),
    Range::new(1846, 1, -1041),
    Range::new(1847, 1, -1722),
    Range::new(1848, 1, -1719),
    Range::new(1849, 1, -1721),
    Range::new(1850, 1, -1723),
    Range::new(1851, 1, -1725),
    Range::new(1852, 1, -748),
    Range::new(1853, 1, -745),
    Range::new(1854, 1, -747),
    Range::new(1855, 1, -749),
    Range::new(1856, 1, -751),
    Range::new(1857, 1, -1540),
    Range::new(1858, 1, -1537),
    Range::new(1859, 1, -1539),
    Range::new(1860, 1, -1541),
    Range::new(1861, 1, -1543),
    Range::new(1862, 1, -1540),
    Range::new(1863, 1, -1537),
    Range::new(1864, 1, -1539),
    Range::new(1865, 1, -1541),
    Range::new(1866, 1, -1543),
    Range::new(1867, 1, -1540),
    Range::new(1868, 1, -1537),
    Range::new(1869, 1, -1539),
    Range::new(1870, 1, -1541),
    Range::new(1871, 1, -1543),
    Range::new(1872, 1, -1539),
    Range::new(1873, 1, -1541),
    Range::new(1874, 1, -1538),
    Range::new(1875, 1, -1540),
    Range::new(1876, 1, -1542),
    Range::new(1877, 1, -1515),
    Range::new(1878, 1, -1511),
    Range::new(1879, 1, -1509),
    Range::new(1880, 1, -1516),
    Range::new(1881, 1, -1518),
    Range::new(1882, 1, -433),
    Range::new(1883, 1, -426),
    Range::new(1884, 1, -430),
    Range::new(1885, 1, -433),
    Range::new(1886, 1, -435),
    Range::new(1887, 10, -1224),
    Range::new(1897, 1, -1400),
    Range::new(1898, 2, -1396),
    Range::new(1900, 1, -1401),
    Range::new(1901, 1, -1403),
    Range::new(1902, 5, -1094),
    Range::new(1907, 1, -319),
    Range::new(1908, 1, -316),
    Range::new(1909, 1, -318),
    Range::new(1910, 1, -320),
    Range::new(1911, 1, -322),
    Range::new(1912, 1, -142),
    Range::new(1913, 1, -138),
    Range::new(1914, 1, -140),
    Range::new(1915, 1, -142),
    Range::new(1916, 1, -144),
    Range::new(1917, 1, -234),
    Range::new(1918, 1, -224),
    Range::new(1919, 1, -226),
    Range::new(1920, 1, -231),
    Range::new(1921, 1, -233),
    Range::new(1922, 1, -1451),
    Range::new(1923, 1, -1447),
    Range::new(1924, 1, -1449),
    Range::new(1925, 1, -1452),
    Range::new(1926, 1, -1454),
    Range::new(1927, 1, -1134),
    Range::new(1928, 1, -1131),
    Range::new(1929, 1, -1133),
    Range::new(1930, 1, -1135),
    Range::new(1931, 1, -1137),
    Range::new(1932, 5, -1558),
    Range::new(1937, 1, -412),
    Range::new(1938, 1, -409),
    Range::new(1939, 1, -411),
    Range::new(1940, 1, -413),
    Range::new(1941, 1, -415),
    Range::new(1942, 1, -560),
    Range::new(1943, 1, -557),
    Range::new(1944, 1, -559),
    Range::new(1945, 1, -561),
    Range::new(1946, 1, -563),
    Range::new(1947, 5, -1053),
    Range::new(1952, 10, -36),
    Range::new(1962, 5, -349),
    Range::new(1967, 5, -37),
    Range::new(1972, 1, 5),
    Range::new(1973, 1, 8),
    Range::new(1974, 1, 6),
    Range::new(1975, 2, 3),
    Range::new(1977, 1, 6),
    Range::new(1978, 4, 7),
    Range::new(2022, 1, -294),
    Range::new(2023, 1, -1901),
    Range::new(2024, 1, -1900),
    Range::new(2025, 1, -1902),
    Range::new(2026, 2, -407),
    Range::new(2028, 2, -521),
    Range::new(2030, 2, -1053),
    Range::new(2032, 2, -1106),
    Range::new(2034, 1, -656),
    Range::new(2035, 1, -654),
    Range::new(2036, 1, -656),
    Range::new(2037, 1, -658),
    Range::new(2038, 3, -1498),
    Range::new(2041, 1, -69),
    Range::new(2042, 1, -67),
    Range::new(2043, 1, -69),
    Range::new(2044, 1, -71),
    Range::new(2045, 2, -56),
    Range::new(2047, 2, -1806),
];

const V26_4_1_SPAWN_CONDITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_SPAWN_CONDITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 3, 0)];

const V26_4_1_STAT_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_1_STAT_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 9, 0)];

const V26_4_1_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_4_1_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

const V26_4_1_TEST_FUNCTION_TO_CLIENT: &[Range] = &[Range::new(0, 1, 0)];

const V26_4_1_TEST_FUNCTION_TO_REFERENCE: &[Range] = &[Range::new(0, 1, 0)];

const V26_4_1_TEST_INSTANCE_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_TEST_INSTANCE_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 2, 0)];

const V26_4_1_TRIGGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 58, 0)];

const V26_4_1_TRIGGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 58, 0)];

const V26_4_1_VILLAGER_PROFESSION_TO_CLIENT: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_VILLAGER_PROFESSION_TO_REFERENCE: &[Range] = &[Range::new(0, 15, 0)];

const V26_4_1_VILLAGER_TYPE_TO_CLIENT: &[Range] = &[Range::new(0, 7, 0)];

const V26_4_1_VILLAGER_TYPE_TO_REFERENCE: &[Range] = &[Range::new(0, 7, 0)];

static V26_4_1: Tables = Tables {
    registries: [
        Some(RegistryTables {
            to_client: V26_4_1_ACTIVITY_TO_CLIENT,
            to_reference: V26_4_1_ACTIVITY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ATTRIBUTE_TO_CLIENT,
            to_reference: V26_4_1_ATTRIBUTE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ATTRIBUTE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ATTRIBUTE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_BLOCK_TO_CLIENT,
            to_reference: V26_4_1_BLOCK_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_BLOCK_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_4_1_BLOCK_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        Some(RegistryTables {
            to_client: V26_4_1_CONSUME_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_CONSUME_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_CONTEXT_FLOAT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_CONTEXT_FLOAT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_CONTEXT_INT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_CONTEXT_INT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_1_CREATIVE_MODE_TAB_TO_CLIENT,
            to_reference: V26_4_1_CREATIVE_MODE_TAB_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_CUSTOM_STAT_TO_CLIENT,
            to_reference: V26_4_1_CUSTOM_STAT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_DATA_COMPONENT_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_DATA_COMPONENT_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_DATA_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_DATA_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_DEBUG_SUBSCRIPTION_TO_CLIENT,
            to_reference: V26_4_1_DEBUG_SUBSCRIPTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_DIALOG_ACTION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_DIALOG_ACTION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_DIALOG_BODY_TYPE_TO_CLIENT,
            to_reference: V26_4_1_DIALOG_BODY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_DIALOG_TYPE_TO_CLIENT,
            to_reference: V26_4_1_DIALOG_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENCHANTMENT_EFFECT_COMPONENT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENCHANTMENT_ENTITY_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENCHANTMENT_LEVEL_BASED_VALUE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENCHANTMENT_LOCATION_BASED_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENCHANTMENT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENCHANTMENT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENCHANTMENT_VALUE_EFFECT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENTITY_SUB_PREDICATE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENTITY_SUB_PREDICATE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ENTITY_TYPE_TO_CLIENT,
            to_reference: V26_4_1_ENTITY_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_1_FLOAT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_FLOAT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_FLUID_TO_CLIENT,
            to_reference: V26_4_1_FLUID_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_GAME_EVENT_TO_CLIENT,
            to_reference: V26_4_1_GAME_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_GAME_RULE_TO_CLIENT,
            to_reference: V26_4_1_GAME_RULE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_HEIGHT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_HEIGHT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_INCOMING_RPC_METHODS_TO_CLIENT,
            to_reference: V26_4_1_INCOMING_RPC_METHODS_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_INPUT_CONTROL_TYPE_TO_CLIENT,
            to_reference: V26_4_1_INPUT_CONTROL_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_INT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_INT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_ITEM_TO_CLIENT,
            to_reference: V26_4_1_ITEM_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_LOOT_CONDITION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_LOOT_CONDITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_LOOT_FUNCTION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_LOOT_FUNCTION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_LOOT_NBT_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_LOOT_NBT_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_LOOT_POOL_ENTRY_TYPE_TO_CLIENT,
            to_reference: V26_4_1_LOOT_POOL_ENTRY_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_LOOT_SCORE_PROVIDER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_LOOT_SCORE_PROVIDER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_MAP_DECORATION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_MAP_DECORATION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_MEMORY_MODULE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_MEMORY_MODULE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_MENU_TO_CLIENT,
            to_reference: V26_4_1_MENU_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_MOB_EFFECT_TO_CLIENT,
            to_reference: V26_4_1_MOB_EFFECT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_NUMBER_FORMAT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_NUMBER_FORMAT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_OUTGOING_RPC_METHODS_TO_CLIENT,
            to_reference: V26_4_1_OUTGOING_RPC_METHODS_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_PARTICLE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_PARTICLE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_PERMISSION_CHECK_TYPE_TO_CLIENT,
            to_reference: V26_4_1_PERMISSION_CHECK_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_PERMISSION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_PERMISSION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_POINT_OF_INTEREST_TYPE_TO_CLIENT,
            to_reference: V26_4_1_POINT_OF_INTEREST_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_POS_RULE_TEST_TO_CLIENT,
            to_reference: V26_4_1_POS_RULE_TEST_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_POSITION_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_POSITION_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_POTION_TO_CLIENT,
            to_reference: V26_4_1_POTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_RECIPE_BOOK_CATEGORY_TO_CLIENT,
            to_reference: V26_4_1_RECIPE_BOOK_CATEGORY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_RECIPE_DISPLAY_TO_CLIENT,
            to_reference: V26_4_1_RECIPE_DISPLAY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_RECIPE_SERIALIZER_TO_CLIENT,
            to_reference: V26_4_1_RECIPE_SERIALIZER_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_RECIPE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_RECIPE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_RULE_BLOCK_ENTITY_MODIFIER_TO_CLIENT,
            to_reference: V26_4_1_RULE_BLOCK_ENTITY_MODIFIER_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_1_SENSOR_TYPE_TO_CLIENT,
            to_reference: V26_4_1_SENSOR_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_SLOT_DISPLAY_TO_CLIENT,
            to_reference: V26_4_1_SLOT_DISPLAY_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_SLOT_SOURCE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_SLOT_SOURCE_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_SOUND_EVENT_TO_CLIENT,
            to_reference: V26_4_1_SOUND_EVENT_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_SPAWN_CONDITION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_SPAWN_CONDITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_STAT_TYPE_TO_CLIENT,
            to_reference: V26_4_1_STAT_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_CLIENT,
            to_reference: V26_4_1_TEST_ENVIRONMENT_DEFINITION_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_TEST_FUNCTION_TO_CLIENT,
            to_reference: V26_4_1_TEST_FUNCTION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_TEST_INSTANCE_TYPE_TO_CLIENT,
            to_reference: V26_4_1_TEST_INSTANCE_TYPE_TO_REFERENCE,
        }),
        None,
        Some(RegistryTables {
            to_client: V26_4_1_TRIGGER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_TRIGGER_TYPE_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_VILLAGER_PROFESSION_TO_CLIENT,
            to_reference: V26_4_1_VILLAGER_PROFESSION_TO_REFERENCE,
        }),
        Some(RegistryTables {
            to_client: V26_4_1_VILLAGER_TYPE_TO_CLIENT,
            to_reference: V26_4_1_VILLAGER_TYPE_TO_REFERENCE,
        }),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ],
    block_states: V26_4_1_BLOCK_STATES,
    block_state_count: 37840,
};

pub(crate) fn tables(protocol: Protocol) -> Option<&'static Tables> {
    match protocol {
        Protocol::V26_1 => Some(&V26_1),
        Protocol::V26_2 => Some(&V26_2),
        Protocol::V26_3 => None,
        Protocol::V26_4 => Some(&V26_4),
        Protocol::V26_4_1 => Some(&V26_4_1),
    }
}

pub(crate) fn bed_block_entity_type(protocol: Protocol) -> Option<i32> {
    match protocol {
        Protocol::V26_1 => Some(25),
        Protocol::V26_2 => None,
        Protocol::V26_3 => None,
        Protocol::V26_4 => None,
        Protocol::V26_4_1 => None,
    }
}
