//! Ikony 12×12 pikseli: języki, narzędzia, agenci i akcje. Służą jako kafelki, a także jako woksele na scenie.
use crate::screen::{Frame, Rect};
use crate::theme::{festive, ground, Rgb};

pub const SIZE: usize = 12;
pub type Art = [&'static str; SIZE];

pub fn ink(c: u8) -> Option<Rgb> {
    Some(match c {
        b'k' => Rgb(44, 46, 56),
        b'w' => Rgb(245, 245, 245),
        b's' => Rgb(158, 164, 176),
        b'd' => Rgb(78, 84, 98),
        b'r' => Rgb(232, 66, 58),
        b'R' => Rgb(158, 34, 40),
        b'o' => Rgb(255, 128, 56),
        b'O' => Rgb(190, 82, 32),
        b'y' => Rgb(255, 208, 66),
        b'Y' => Rgb(204, 148, 28),
        b'g' => Rgb(92, 196, 92),
        b'G' => Rgb(42, 122, 62),
        b'c' => Rgb(38, 196, 226),
        b'C' => Rgb(10, 126, 156),
        b'b' => Rgb(66, 140, 245),
        b'B' => Rgb(34, 78, 160),
        b'p' => Rgb(156, 108, 246),
        b'P' => Rgb(96, 62, 176),
        b'n' => Rgb(164, 106, 62),
        b'N' => Rgb(104, 64, 38),
        b'm' => Rgb(244, 100, 164),
        b't' => Rgb(246, 212, 164),
        _ => return None,
    })
}

/// Strój na święta: Klaudzik dostaje czapkę. Pytamy przy rysowaniu, bo listy powstają w innym wątku.
pub fn dressed(a: &'static Art) -> &'static Art {
    if !festive() || get("claude") != Some(a) { return a }
    get("claude-xmas").unwrap_or(a)
}

pub fn get(id: &str) -> Option<&'static Art> {
    let id = match id {
        "rustc" | "rustup" => "rust",
        "g++" | "mingw" => "gcc",
        "antigravity" => "agy",
        "pwsh" | "new-powershell" => "powershell",
        "open-project" => "folder",
        "pip3" => "pip",
        x => x,
    };
    ICONS.iter().find(|i| i.0 == id).map(|i| &i.1)
}

/// Rysuje ikonę w pikselach z półbloków. `y` liczy się w połówkach wiersza, `alpha` wygasza ją w tło kafelka.
pub fn paint(f: &mut Frame, clip: Rect, x: i32, y: i32, art: &'static Art, bg: Rgb, alpha: f32) {
    let art = dressed(art);
    let px = |cx: i32, cy: i32| -> Rgb {
        let (ix, iy) = (cx - x, cy - y);
        let c = if iy >= 0 { art.get(iy as usize).and_then(|r| r.as_bytes().get(ix as usize)).and_then(|c| ink(*c)) } else { None };
        c.map_or(bg, |c| bg.mix(c, alpha))
    };
    for cy in y.div_euclid(2)..=(y + SIZE as i32 - 1).div_euclid(2) {
        for cx in x..x + SIZE as i32 {
            if !clip.has(cx, cy) { continue }
            let (a, b) = (px(cx, cy * 2), px(cx, cy * 2 + 1));
            if a == b { f.put(cx, cy, ' ', ground(), a) } else { f.put(cx, cy, '▀', a, b) }
        }
    }
}

pub const ICONS: &[(&str, Art)] = &[
    ("node", [
        ".....gg.....", "...gggggg...", ".gggggggggg.", ".ggwwwwwggg.", ".ggwwwwwwgg.", ".ggwwggwwgg.",
        ".ggwwggwwgg.", ".ggwwggwwgg.", ".ggwwggwwgg.", ".GGGGGGGGGG.", "...GGGGGG...", ".....GG.....",
    ]),
    ("npm", [
        "rrrrrrrrrrrr", "rrrrrrrrrrrr", "rrwwwwwwwwrr", "rrwwwwwwwwrr", "rrwwwwrrwwrr", "rrwwwwrrwwrr",
        "rrwwwwrrwwrr", "rrwwwwrrwwrr", "rrwwwwrrwwrr", "rrwwwwrrwwrr", "RRRRRRRRRRRR", "RRRRRRRRRRRR",
    ]),
    ("pnpm", [
        "yyy.yyy.yyy.", "yyy.yyy.yyy.", "yyy.yyy.yyy.", "............", "....yyy.yyy.", "....yyy.yyy.",
        "....yyy.yyy.", "............", "www.www.www.", "www.www.www.", "www.www.www.", "............",
    ]),
    ("yarn", [
        "...bbbbbb...", ".bbbbwwbbbb.", ".bbbwwwwbbb.", "bbbwwwwwwbbb", "bbbwwkwkwbbb", "bbwwwwwwwbbb",
        "bbbwwwwwwwbb", "bbbbwwwwwwbb", "bbbwwwwwwwbb", ".bwwwwwwbbb.", ".BBBwwBBBBB.", "...BBBBBB...",
    ]),
    ("bun", [
        "............", "....tttt....", "..ttwwtttt..", ".ttwwtttttt.", "tttttttttttt", "tttttttttttt",
        "ttkkttttkktt", "ttkkttttkktt", "tmmttkkttmmt", ".tttttrtttt.", "..nttttttn..", "....nnnn....",
    ]),
    ("deno", [
        "...wwwwww...", ".wwwwwwwwww.", ".wwwwkkkwww.", "wwwwkkkkkwww", "wwwkkkwkkkww", "wwwkkkkkkkkw",
        "wwwkkkkkwwww", "wwkkkkkkwwww", "wwkkkkkkwwww", ".wkkkkkkkww.", ".kkkkkkkkww.", "...kkkkkk...",
    ]),
    ("rust", [
        "..O.OOOO.O..", ".OOOOOOOOOO.", "OOoo....ooOO", ".OooooooooO.", "OO.oo...ooOO", "OO.ooooooo.O",
        "O..oooooo.OO", "OO.oo..oo.OO", ".Oooo..oooO.", "OOo......oOO", ".OOOOOOOOOO.", "..O.OOOO.O..",
    ]),
    ("cargo", [
        "............", ".tttttttttt.", "tnnnnnnnnnnt", "tntnnnnnntnt", "tnntnnnntnnt", "tnnntnntnnnt",
        "tnnnnttnnnnt", "tnnntnntnnnt", "tnntnnnntnnt", "tntnnnnnntnt", "tnnnnnnnnnnt", ".NNNNNNNNNN.",
    ]),
    ("msvc", [
        ".........pp.", "........pppp", ".p.....ppppp", "pppp..pppPPP", "PPpppppp.PPP", ".PPpppp..PPP",
        ".PPpppp..PPP", "PPpppppp.PPP", "pppp..pppPPP", ".p.....ppppp", "........pppp", ".........pp.",
    ]),
    ("gcc", [
        "nn........nn", "n.nn....nn.n", "nn.nnnnnn.nn", ".nnnnnnnnnn.", "..nwknnkwn..", "..nnnnnnnn..",
        "...nttttn...", "...tttttt...", "...tkttkt...", "....tttt....", "....NNNN....", ".....NN.....",
    ]),
    ("clang", [
        "...bbbbbb...", ".bbbbbbbbbb.", ".bbb....bbb.", "bbb......bb.", "bbb..o..o...", "bbb.ooooooo.",
        "bbb..o..o...", "bbb.ooooooo.", "bbb..o..o...", ".BBB....BBB.", ".BBBBBBBBBB.", "...BBBBBB...",
    ]),
    ("python", [
        "...bbbbbb...", "..bbwbbbbb..", "..bbbbbbbb..", "......bbbb..", ".bbbbbbbbbyy", "bbbbbbbbbyyy",
        "bbbyyyyyyyyy", "bbyyyyyyyyy.", "..yyyy......", "..yyyyyyyy..", "..yyyyywyy..", "...yyyyyy...",
    ]),
    ("pip", [
        "............", ".....bb.....", "...bbbbbb...", ".bbbbbbbbbb.", "byybbbbbbyyb", "bbbyybbyybbb",
        "bbbbbyybbbbb", "BBBBByyBBBBB", "BBBBByyBBBBB", ".BBBByyBBBB.", "...BByyBB...", ".....yy.....",
    ]),
    ("uv", [
        "mmmmmmmmmmmm", "mmmmmmmmmmmm", "mwwmmmmmmwwm", "mwwmmmmmmwwm", "mwwmmmmmmwwm", "mwwmmmmmmwwm",
        "mwwmmmmmmwwm", "mwwwmmmmwwwm", "mmwwwwwwwwwm", "mmmwwwwwmwwm", "mmmmmmmmmmmm", "PPPPPPPPPPPP",
    ]),
    ("conda", [
        "....g.gg....", "..gg.ggg.g..", ".gg.g...ggg.", ".g.g.....gg.", "ggg.........", "g.g.........",
        "ggg.........", "g.g.........", ".g.g.....gg.", ".GG.G...GGG.", "..GG.GGG.G..", "....G.GG....",
    ]),
    ("dotnet", [
        ".pppppppppp.", "pppppppppppp", "pwwpppppwwpp", "pwwwppppwwpp", "pwwwwpppwwpp", "pwwpwwppwwpp",
        "pwwppwwpwwpp", "pwwpppwwwwpp", "pwwppppwwwpp", "pwwpppppwwpp", "PPPPPPPPPPPP", ".PPPPPPPPPP.",
    ]),
    ("java", [
        ".....r......", "......rr....", ".....rr.....", "....rr..r...", "....r..r....", ".....r.r....",
        "............", ".bbbbbbbb.b.", ".bbbbbbbbb.b", ".bbbbbbbb.b.", "..bbbbbb....", "BBBBBBBBBB..",
    ]),
    ("maven", [
        ".........mrr", ".......mmrro", "......mmrro.", ".....pmmro..", "....ppmmr...", "...pppmm....",
        "...ppPm.....", "..bpPp......", "..bPb.......", ".bb.........", ".b..........", "b...........",
    ]),
    ("gradle", [
        "............", ".....CCCC...", "...CCCCCCC..", "..CCCCCCCCC.", ".CCCCCCCwkCC", ".CCCCCCCCCCC",
        "CCCCCCCCC.CC", "CCCCCCCCC.CC", "CCCCCCCCC.C.", "CCC.CCC.....", "CCC.CCC.....", "CCC.CCC.....",
    ]),
    ("go", [
        ".cc......cc.", "ccccccccccc.", ".cwwwccwwwc.", ".wwwwwwwwww.", ".wwkwccwkww.", ".cwwwkkwwwc.",
        ".cccwwwwccc.", ".cccwwwwccc.", "tccccccccctt", ".cccccccccc.", ".cccccccccc.", "..tt....tt..",
    ]),
    ("php", [
        "............", "............", "...pppppp...", ".pppppppppp.", "pkkkpkpkkkkp", "pkpkpkpkpkpk",
        "pkkkpkkkpkkk", "pkpppkpkpkpp", "PkPPPkPkPkPP", ".PPPPPPPPPP.", "...PPPPPP...", "............",
    ]),
    ("composer", [
        "....NNNN....", "...NNNNNN...", "...NttttN...", "...tkttkt...", "...tttttt..w", "....trrt..w.",
        "..kkwwwwkkw.", ".kkkkwwkkkt.", ".kkkkrrkkk..", ".tkkkwwkkk..", "..kkkwwkkk..", "..kkk..kkk..",
    ]),
    ("ruby", [
        "............", "..rrrrrrrr..", ".rmrrmmrrmr.", "rmrrmmmmrrmr", "rrrrrrrrrrrr", "RrrRrrrrRrrR",
        ".RrrRrrRrrR.", "..RrrRRrrR..", "...RrrrrR...", "....RrrR....", ".....RR.....", "............",
    ]),
    ("bundler", [
        "............", "..bbbbbbbb..", ".bcbbccbbcb.", "bcbbccccbbcb", "bbbbbbbbbbbb", "BbbBbbbbBbbB",
        ".BbbBbbBbbB.", "..BbbBBbbB..", "...BbbbbB...", "....BbbB....", ".....BB.....", "............",
    ]),
    ("docker", [
        "............", ".....bb.....", ".....bb.....", "..bb.bb.bb..", "..bb.bb.bb..", "............",
        "bbbbbbbbb.bb", "bbbbbbbbbbbb", "bbwbbbbbbbb.", ".bbbbbbbbb..", "..BBBBBBB...", "............",
    ]),
    ("git", [
        ".....oo.....", "....oooo....", "...owwooo...", "..oowwoooo..", ".ooooowwooo.", "ooooooowwooo",
        "oooowwoowwoo", ".ooowwoooow.", "..oowwoooo..", "...owwooo...", "....OOOO....", ".....OO.....",
    ]),
    ("wsl", [
        "....kkkk....", "...kkkkkk...", "...kwkkwk...", "...kyyyyk...", "...kwyywk...", "..kkwwwwkk..",
        ".kkwwwwwwkk.", ".kkwwwwwwkk.", ".kkwwwwwwkk.", "..kwwwwwwk..", ".yyywwwwyyy.", ".yyyy..yyyy.",
    ]),
    ("cmake", [
        ".....rb.....", "....rrbb....", "....rrbb....", "...rrrbbb...", "...rrssbb...", "..rrsssbbb..",
        "..rrssssbb..", ".rrsssssbbb.", ".rrgggggsbb.", "rrggggggggbb", "rggggggggggb", "gggggggggggg",
    ]),
    ("ninja", [
        "...dddddd...", ".dddddddddd.", ".dddddddddd.", "rrrrrrrrrrrr", "dttttttttttd", "dtwkttttkwtd",
        "dttttttttttd", "dddddddddddd", "dddddddddddd", ".dddddddddd.", "..dddddddd..", "............",
    ]),
    ("make", [
        "............", "...ssssss...", "..sssssssss.", ".ssssssssss.", "...sssss..s.", "....nn......",
        "....nn......", "....nn......", "....nn......", "....nn......", "....nn......", "....NN......",
    ]),
    // Agenci
    ("codex", [
        "....wwww....", "..wwwwwwww..", ".www.ww.www.", ".ww.wwww.ww.", "ww.ww..ww.ww", "wwww.ww.wwww",
        "wwww.ww.wwww", "ww.ww..ww.ww", ".ww.wwww.ww.", ".www.ww.www.", "..ssssssss..", "....ssss....",
    ]),
    ("claude", [
        ".....oo.....", ".oo..oo..oo.", ".ooo.oo.ooo.", "..oooooooo..", "...oooooo...", "oooooooooooo",
        "oooooooooooo", "...oooooo...", "..oooooooo..", ".ooo.oo.ooo.", ".oo..oo..oo.", ".....oo.....",
    ]),
    ("gemini", [
        ".....bb.....", ".....bb.....", "....bbbb....", "....bbbb....", "..bbbbbbbb..", "bbbbbbpppppp",
        "bbbbbbpppppp", "..bbppppmm..", "....ppmm....", "....pmmm....", ".....mm.....", ".....mm.....",
    ]),
    ("agy", [
        "............", ".....yy.....", "....ygoy....", "...yg..oy...", "...gg..oo...", "..gg....oo..",
        "..gc....or..", ".cc......rr.", ".cb......rm.", "bbb......mmm", "bb........mm", "............",
    ]),
    ("opencode", [
        "ssssssssssss", "ssssssssssss", "ss........ss", "ss........ss", "ss........ss", "ss..wwww..ss",
        "ss..wwww..ss", "ss..wwww..ss", "ss..wwww..ss", "ss........ss", "ssssssssssss", "dddddddddddd",
    ]),
    ("aider", [
        ".....gg.....", "....gggg....", "....gggg....", "...gg..gg...", "...gg..gg...", "..ggg..ggg..",
        "..gg....gg..", "..gggggggg..", ".gggggggggg.", ".gg......gg.", "GGG......GGG", "GG........GG",
    ]),
    ("cursor", [
        ".....ww.....", "...wwwwww...", ".wwwwwwwwww.", "sswwwwwwwwdd", "sssswwwwdddd", "sswwwwwwwwdd",
        "sssswwwwdddd", "ssssswwddddd", "ssssswwddddd", ".sssswwdddd.", "...ssswdd...", ".....sd.....",
    ]),
    ("vscode", [
        "........bb..", ".......bbbb.", ".b....bbbbbb", "bbb..bbb.ccc", ".bbbbbb..ccc", "..bbbb...ccc",
        "..bbbb...ccc", ".bbbbbb..ccc", "bbb..bbb.ccc", ".b....bbbbcc", ".......bbbb.", "........bb..",
    ]),
    ("codex-cloud", [
        "............", "............", ".....www....", "...wwwwwww..", "..wwwwwwww..", ".wwwwwwwwww.",
        "wwwwwwwwwwww", "wwwwwwwwwwww", "wwwwwwwwwwww", ".ssssssssss.", "............", "............",
    ]),
    // Ustawienia
    ("on", [
        "............", "............", "..gggggggg..", ".gggggwwwgg.", "ggggggwwwwgg", "gggggwwwwwwg",
        "gggggwwwwwwg", "ggggggwwwwgg", ".GGGGGwwwGG.", "..GGGGGGGG..", "............", "............",
    ]),
    ("off", [
        "............", "............", "..dddddddd..", ".ddsssddddd.", "ddssssdddddd", "dssssssddddd",
        "dssssssddddd", "ddssssdddddd", ".ddsssddddd.", "..dddddddd..", "............", "............",
    ]),
    ("slider", [
        "............", "..mm........", ".mmmm.......", "ddmmdddddddd", "..mm........", ".......mm...",
        "......mmmm..", "dddddddmmddd", ".......mm...", "...mm.......", "ddmmmmdddddd", "...mm.......",
    ]),
    ("trash", [
        "....ssss....", ".ssssssssss.", "............", "..rrrrrrrr..", "..rwrwrwrr..", "..rwrwrwrr..",
        "..rwrwrwrr..", "..rwrwrwrr..", "..rwrwrwrr..", "..rwrwrwrr..", "..RRRRRRRR..", "...RRRRRR...",
    ]),
    ("more", [
        "............", ".sss.sss.sss", ".sss.sss.sss", ".sss.sss.sss", "............", ".sss.sss.sss",
        ".sss.sss.sss", ".sss.sss.sss", "............", ".ddd.ddd.ddd", ".ddd.ddd.ddd", ".ddd.ddd.ddd",
    ]),
    // Projekty i akcje
    ("tree", [
        ".....yy.....", "....yyyy....", ".....gg.....", "....grgg....", "...gggggg...", "....gggy....",
        "...gbgggg...", "..gggggggr..", "...ggyggg...", "..grgggggg..", ".gggggbgggg.", ".....nn.....",
    ]),
    // Klaudzik w czapce Mikołaja: zastępuje ikonę Claude w trybie świątecznym.
    ("claude-xmas", [
        "....rrrrr...", "...rrrrrrww.", "..rrrrrr.ww.", ".wwwwwwwwww.", ".wwwwwwwwww.", "..oooooooo..",
        "..okooooko..", "oookooookooo", "oooooooooooo", "..oooooooo..", "..o.o..o.o..", "..o.o..o.o..",
    ]),
    ("add-project", [
        "............", ".yyyy.......", "yyyyyy......", "YYYYYYYYYYY.", "YYwwwwwwwYY.", "yyyyyyyyyyyy",
        "yyyyyygGyyyy", "yyyyyygGyyyy", "yyyygggGGGyy", "yyyyyygGyyyy", "YYYYYYgGYYYY", "............",
    ]),
    ("disk", [
        "............", "..ssssssss..", ".ssssssssss.", ".ssddddddss.", ".sddwwwwdds.", ".sddwkkwdds.",
        ".sddwwwwdds.", ".ssddddddss.", ".ssssssssss.", "dddddddddddd", "ddgdbddddkkd", "dddddddddddd",
    ]),
    ("folder", [
        "............", ".bbbb.......", "bbbbbb......", "BBBBBBBBBBB.", "BBwwwwwwwBB.", "bbbbbbbbbbbb",
        "bbbbbbbbbbbb", "bbbbbbbbbbbb", "bbbbbbbbbbbb", "bbbbbbbbbbbb", "BBBBBBBBBBBB", "............",
    ]),
    ("repo", [
        ".nnnnnnnnnn.", "nnnnnnnnnnnn", "nntnnnnnnnnn", "nnnnnnnnnnnn", "nntnnnnnnnnn", "nnnnnnnnnnnn",
        "nntnnnnnnnnn", "nnnnnnnnnnnn", "nwwwwwwwwwwn", "nwrwrwwwwwwn", ".nrrrnnnnnn.", "..r.r.......",
    ]),
    ("new-terminal", [
        "wwwwwwwwwwww", "wwwwwwwwkwrw", "dddddddddddd", "dgdddddddddd", "ddgddddddddd", "dddgdddddddd",
        "ddgddddddddd", "dgddwwwddddd", "dddddddddddd", "dddddddddddd", "dddddddddddd", "............",
    ]),
    ("powershell", [
        "..bbbbbbbbbb", "..bbbbbbbbbb", ".bbwbbbbbbbb", ".bbbwbbbbbb.", ".bbbbwbbbbb.", "bbbbbbwbbbb.",
        "bbbbbwbbbb..", "bbbbwbbbbb..", "bbbwbwwwbb..", "bbbbbbbbb...", "BBBBBBBBB...", "............",
    ]),
    ("search-history", [
        "...yyyyy....", "..y.....y...", ".y..www..y..", "y..w......y.", "y..w......y.", "y.........y.",
        "y.........y.", ".y.......y..", "..y.....yy..", "...yyyyyyyn.", ".........nnn", "..........nn",
    ]),
    ("scan", [
        "...gggggg...", ".gg......gg.", ".g..gggg..g.", "g..g....gg.g", "g.g....g.g.g", "g.g..gg..g.g",
        "g.g..gg..g.g", "g.g......g.g", "g..g....g..g", ".g..gggg..g.", ".GG......GG.", "...GGGGGG...",
    ]),
    ("aliases", [
        "............", "yyyyyyy.....", "yyyyyyyy....", "yywwyyyyy...", "yywwyyyyyy..", "yyyyyyyyyyy.",
        "yyyyyyyyyyyy", ".yyyyyyyyyyy", "..yyyyyyyyy.", "...yyyyyyy..", "....YYYYY...", ".....YYY....",
    ]),
    ("plugins", [
        "....ppp.....", "....ppp.....", "ppppppppp...", "ppppppppp...", "ppppppppp...", "ppppppppppp.",
        "ppppppppppp.", "ppppppppppp.", "ppppppppp...", "ppp...ppp...", "PPP...PPP...", "PPPP.PPPP...",
    ]),
    ("settings", [
        ".....mm.....", ".mm.mmmm.mm.", ".mmmmmmmmmm.", "..mmmmmmmm..", ".mmmm..mmmm.", "mmmm....mmmm",
        "mmmm....mmmm", ".mmmm..mmmm.", "..mmmmmmmm..", ".mmmmmmmmmm.", ".mm.mmmm.mm.", ".....mm.....",
    ]),
    ("doctor", [
        "............", "..rr....rr..", ".rrrr..rrrr.", "rrwrrrrrrrrr", "rrrrwrrrrrrr", "rrrwwrrwrrrr",
        "wwwwrwrwwwww", ".rrrrwwrrrr.", "..rrrrwrrr..", "...rrrrrr...", "....RRRR....", ".....RR.....",
    ]),
    ("system", [
        "ssssssssssss", "sbbbbbbbbbbs", "sbwwbbbbbbbs", "sbbbbbbbbbbs", "sbwwwwwbbbbs", "sbbbbbbbbbbs",
        "sbwwwbbbbbbs", "ssssssssssss", ".....dd.....", ".....dd.....", "...dddddd...", "............",
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_square_and_use_known_inks() {
        for (id, art) in ICONS {
            for row in art {
                assert_eq!(row.len(), SIZE, "{id}: {row}");
                assert!(row.bytes().all(|c| c == b'.' || ink(c).is_some()), "{id}: {row}");
            }
        }
    }
}
