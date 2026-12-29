use crate::build::{BUILDS, Build};
use crate::log;
use crate::mem::read;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[derive(Clone, Copy)]
pub struct Game {
    pub base: u64,
    pub build: &'static Build,
}

struct Identified {
    build: &'static Build,
    size_of_image: u32,
    /// Larger than the build's own image: a runner's converted copy of the
    /// title, with sections appended behind the original image (the native
    /// versions of Tequila and larp-more-better). The original code, globals
    /// and offsets stay at the same RVAs; only the image size, and possibly
    /// the debug directory, differ. x3GPS recognises the same images by
    /// their code instead of their size; this does the same, with this
    /// trainer's own verified hook sites as the probes.
    converted: bool,
    code_probes: usize,
}

// The title's "start a route" entry, as an extra code probe. Address and
// FNV-1a hash from x3GPS by Alexr03 (MIT), which uses the same probe to
// recognise a converted image. Another mod may already have detoured this
// entry (x3GPS itself does), so it only ever counts towards acceptance,
// never against it.
const START_ROUTE_RVA: u64 = 0x02a7_80b0;
const START_ROUTE_HASH: u64 = 0x08a8_aa05_6261_37bb;

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash = (hash ^ u64::from(b)) * 0x0000_0100_0000_01b3;
    }
    hash
}

/// How many of this trainer's own verified hook sites still hold their
/// expected bytes, and how many code probes match in total. The sites are
/// spread across the image, so two matches at their exact RVAs in an image
/// at least as large as the build's own identify the build even when the
/// debug directory was rebuilt or dropped by a converter.
fn code_probes(base: u64) -> (usize, usize) {
    let own = [
        crate::gamethread::EXPECT.read(base + crate::gamethread::SITE).is_some(),
        crate::vmhook::EXPECT.read(base + crate::vmhook::SITE).is_some(),
        crate::vmhook::ENTRY_EXPECT.read(base + crate::vmhook::ENTRY).is_some(),
    ];
    let own_matches = own.iter().filter(|&&m| m).count();
    let start_route = read::<[u8; 8]>(base + START_ROUTE_RVA)
        .is_some_and(|bytes| fnv1a(&bytes) == START_ROUTE_HASH);
    (own_matches, own_matches + usize::from(start_route))
}

/// Whether an image of `size_of_image` bytes is `build`: never smaller than
/// the build's own image, and either its CodeView GUID and age match, or
/// its code does. A larger image is a converted copy (see `Identified`).
fn accepts(build: &Build, size_of_image: u32, guid_matches: bool, own_probes: usize, probes: usize) -> bool {
    size_of_image >= build.size_of_image
        && (guid_matches || (own_probes >= 1 && probes >= 2))
}

fn codeview(base: u64, opt: u64) -> Option<([u8; 16], u32)> {
    if read::<u32>(opt + 108)? <= 6 {
        return None;
    }
    let (dbg_rva, dbg_size): (u32, u32) = (read(opt + 112 + 6 * 8)?, read(opt + 112 + 6 * 8 + 4)?);
    if dbg_rva == 0 || dbg_size < 28 {
        return None;
    }
    for k in 0..(dbg_size / 28).min(16) {
        let entry = base + u64::from(dbg_rva) + u64::from(k) * 28;
        if read::<u32>(entry + 12) != Some(2) {
            continue;
        }
        let Some(cv_rva) = read::<u32>(entry + 20) else { continue };
        let cv = base + u64::from(cv_rva);
        if read::<u32>(cv) != Some(0x5344_5352) {
            continue;
        }
        if let (Some(guid), Some(age)) = (read::<[u8; 16]>(cv + 4), read::<u32>(cv + 20)) {
            return Some((guid, age));
        }
    }
    None
}

fn identify(base: u64, module_size: Option<u32>) -> Option<Identified> {
    // The PE header, when it survived loading, gives the image size and
    // the CodeView identity. A converted copy may have either rebuilt, so
    // neither is required on its own: the size Windows reports for the
    // module counts too (that is the size x3GPS compares), and the code
    // probes below can identify the build without a debug directory.
    let header = (|| {
        if read::<u16>(base)? != 0x5a4d {
            return None;
        }
        let pe = base + u64::from(read::<u32>(base + 0x3c)?);
        if read::<u32>(pe)? != 0x0000_4550 || read::<u16>(pe + 0x18)? != 0x20b {
            return None;
        }
        let opt = pe + 0x18;
        Some((read::<u32>(opt + 56)?, codeview(base, opt)))
    })();
    let (header_size, cv) = match header {
        Some((size, cv)) => (Some(size), cv),
        None => (None, None),
    };
    let size_of_image = header_size.into_iter().chain(module_size).max()?;
    // Only an image at least as large as a known build can be that build,
    // converted or not. Checking this first keeps the code probes below
    // away from every smaller module and region in the process.
    if BUILDS.iter().all(|b| size_of_image < b.size_of_image) {
        return None;
    }
    let (own_probes, probes) = code_probes(base);
    BUILDS.iter().find_map(|build| {
        let guid_matches = cv.is_some_and(|(guid, age)| {
            build.codeview_guid == guid && build.codeview_age == age
        });
        accepts(build, size_of_image, guid_matches, own_probes, probes).then_some(Identified {
            build,
            size_of_image,
            converted: size_of_image > build.size_of_image,
            code_probes: probes,
        })
    })
}

fn modules() -> Vec<(u64, Option<u32>)> {
    use windows_sys::Win32::System::ProcessStatus::{GetModuleInformation, MODULEINFO};
    let mut mods = [std::ptr::null_mut(); 2048];
    let mut need = 0u32;
    let proc = unsafe { GetCurrentProcess() };
    if unsafe { EnumProcessModules(proc, mods.as_mut_ptr(), size_of_val(&mods) as u32, &mut need) } == 0 {
        return Vec::new();
    }
    mods[..(need as usize / size_of::<usize>()).min(mods.len())]
        .iter()
        .map(|&m| {
            let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
            let size = (unsafe {
                GetModuleInformation(proc, m, &mut info, size_of::<MODULEINFO>() as u32)
            } != 0)
                .then_some(info.SizeOfImage);
            (m as u64, size)
        })
        .collect()
}

fn regions() -> Vec<u64> {
    let mut out = Vec::new();
    let mut at = 0x1_0000u64;
    while at < 0x7fff_ffff_0000 {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { VirtualQuery(at as *const _, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let base = mbi.BaseAddress as u64;
        if mbi.State == MEM_COMMIT && mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0 && base % 0x1_0000 == 0 {
            out.push(base);
        }
        let Some(next) = base.checked_add((mbi.RegionSize as u64).max(0x1000)) else {
            break;
        };
        if next <= at {
            break;
        }
        at = next;
    }
    out
}

pub fn find_game() -> Option<Game> {
    modules()
        .into_iter()
        .chain(regions().into_iter().map(|base| (base, None)))
        .find_map(|(base, module_size)| {
            identify(base, module_size).map(|found| {
                if found.converted {
                    log!(
                        "locate: converted game image recognised: build {} at {:#x}, image {:#x} bytes \
                         (original {:#x}), {} code probes matched; original RVAs kept",
                        found.build.name,
                        base,
                        found.size_of_image,
                        found.build.size_of_image,
                        found.code_probes
                    );
                }
                Game { base, build: found.build }
            })
        })
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW};

    #[test]
    fn fnv1a_matches_known_values() {
        assert_eq!(super::fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(super::fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn converted_images_are_recognised_by_guid_or_code() {
        let build = &crate::build::BUILDS[0];
        let original = build.size_of_image;
        let converted = original + 0x0040_0000;
        // The original image, as before.
        assert!(super::accepts(build, original, true, 0, 0));
        // A converted, larger image whose debug directory survived.
        assert!(super::accepts(build, converted, true, 0, 0));
        // A converted image with a rebuilt or missing debug directory,
        // recognised by its code alone.
        assert!(super::accepts(build, converted, false, 2, 3));
        assert!(super::accepts(build, converted, false, 1, 2));
        // One probe, or probes none of which are this trainer's own hook
        // sites, do not identify a build.
        assert!(!super::accepts(build, converted, false, 1, 1));
        assert!(!super::accepts(build, converted, false, 0, 2));
        assert!(!super::accepts(build, converted, false, 0, 0));
        // Nothing smaller than the build's own image is that build,
        // whatever its GUID or code claims.
        assert!(!super::accepts(build, original - 0x1000, true, 3, 4));
    }

    #[test]
    fn identifies_mapped_game_image() {
        let Some(exe) = std::env::var_os("MK_GAME_EXE") else { return };
        let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str()).chain([0]).collect();
        let h = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_IMAGE_RESOURCE) };
        assert!(!h.is_null(), "could not map the exe");
        let base = h as u64 & !3;
        assert_eq!(super::identify(base, None).map(|f| f.build.name), Some("1.0.2.1"));
        assert_eq!(super::identify(base + 0x1_0000, None).map(|f| f.build.name), None);
        let g = super::find_game().expect("find_game");
        assert_eq!(g.base, base);
    }
}
