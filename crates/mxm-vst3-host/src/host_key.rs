//! The MXM host key (the kit's `docs/plugin-conventions.md`, *The host's key*), VST3 to CLAP: the
//! parameter a host writes its song's key to, and whether the plugin plays by it now.
//!
//! - **A plugin that offers `IHostKey`** on its component (or its controller), and answers
//!   `getHostKeyParam` with `kResultOk`, is offered as one with the CLAP extension
//!   `dk.mxm.host-key/1`. The parameter's CLAP id is its VST3 id, as every parameter's is, and the
//!   host's value reaches it as any value does: a stepped parameter's step, normalised on the way.
//! - **`wanted`** is `isHostKeyWanted`'s `kResultTrue`.
//! - **The handler offers `IHostKeyHandler`**: the plugin's `hostKeyWantedChanged` raises a flag
//!   and asks for a main-thread callback, where the host's `changed` is called.
//!
//! The interfaces are this crate's own copy of the convention's C++ declarations, as
//! `outputs_in_use.rs`'s are.

#![allow(non_snake_case)]

use std::ffi::{CStr, c_void};

use clack_plugin::extensions::prelude::*;
use vst3::Steinberg::Vst::ParamID;
use vst3::Steinberg::{FUnknown, FUnknownVtbl, kResultOk, kResultTrue, tresult};
use vst3::com_scrape_types::{Class, Construct, Guid, Header, Inherits, Unknown, Wrapper};
use vst3::{ComPtr, Interface};

use crate::outputs_in_use::{guid, interface};

/// The CLAP extension's id.
const HOST_KEY: &CStr = c"dk.mxm.host-key/1";

/// The plugin's interface, on its component.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct IHostKey {
    vtbl: *const IHostKeyVtbl,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct IHostKeyVtbl {
    base: FUnknownVtbl,
    getHostKeyParam: unsafe extern "system" fn(this: *mut IHostKey, id: *mut ParamID) -> tresult,
    isHostKeyWanted: unsafe extern "system" fn(this: *mut IHostKey) -> tresult,
}

/// The host's interface, on the handler.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct IHostKeyHandler {
    vtbl: *const IHostKeyHandlerVtbl,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct IHostKeyHandlerVtbl {
    base: FUnknownVtbl,
    hostKeyWantedChanged: unsafe extern "system" fn(this: *mut IHostKeyHandler) -> tresult,
}

/// What the handler does.
pub(crate) trait IHostKeyHandlerTrait {
    unsafe fn hostKeyWantedChanged(&self) -> tresult;
}

interface!(
    IHostKey,
    IHostKeyVtbl,
    0x4243E0CA,
    0xC9BF4C51,
    0x86681CDC,
    0xF57B7B7D
);
interface!(
    IHostKeyHandler,
    IHostKeyHandlerVtbl,
    0xBF7619FC,
    0x028A456C,
    0x9340F64F,
    0x27ECA2F0
);

impl IHostKeyHandler {
    const fn make_vtbl<C, W, const OFFSET: isize>() -> IHostKeyHandlerVtbl
    where
        C: IHostKeyHandlerTrait + Class,
        W: Wrapper<C>,
    {
        unsafe extern "system" fn hostKeyWantedChanged<C, W, const OFFSET: isize>(
            this: *mut IHostKeyHandler,
        ) -> tresult
        where
            C: IHostKeyHandlerTrait + Class,
            W: Wrapper<C>,
        {
            // SAFETY: called through the vtable `W` made for this object, at `OFFSET`.
            unsafe {
                let header = (this as *mut u8).offset(-OFFSET) as *mut Header<C>;
                (*W::data_from_header(header)).hostKeyWantedChanged()
            }
        }

        IHostKeyHandlerVtbl {
            base: FUnknown::make_vtbl::<C, W, OFFSET>(),
            hostKeyWantedChanged: hostKeyWantedChanged::<C, W, OFFSET>,
        }
    }
}

// SAFETY: `OBJ` points to a vtable of this interface's layout, made for `C`.
unsafe impl<C, W, const OFFSET: isize> Construct<C, W, OFFSET> for IHostKeyHandler
where
    C: IHostKeyHandlerTrait + Class,
    W: Wrapper<C>,
{
    const OBJ: Self = IHostKeyHandler {
        vtbl: &Self::make_vtbl::<C, W, OFFSET>(),
    };
}

/// The parameter the plugin names for the host's key. `None` when it names none.
///
/// # Safety
///
/// On the main thread, `plugin` a live object's.
pub(crate) unsafe fn param(plugin: &ComPtr<IHostKey>) -> Option<ParamID> {
    let ptr = plugin.as_ptr();
    let mut id = 0;
    // SAFETY: the caller's; the plugin's own function, through its own vtable.
    (unsafe { ((*(*ptr).vtbl).getHostKeyParam)(ptr, &mut id) } == kResultOk).then_some(id)
}

/// Whether the plugin plays by the key now.
///
/// # Safety
///
/// As [`param`].
pub(crate) unsafe fn wanted(plugin: &ComPtr<IHostKey>) -> bool {
    let ptr = plugin.as_ptr();
    // SAFETY: as above.
    unsafe { ((*(*ptr).vtbl).isHostKeyWanted)(ptr) == kResultTrue }
}

/// The CLAP extension's plugin side, as C lays it out.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct RawPluginHostKey {
    param: Option<unsafe extern "C" fn(plugin: *const clap_plugin, id: *mut u32) -> bool>,
    wanted: Option<unsafe extern "C" fn(plugin: *const clap_plugin) -> bool>,
}

/// The CLAP extension's host side, as C lays it out.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct RawHostHostKey {
    changed: Option<unsafe extern "C" fn(host: *const c_void)>,
}

/// The CLAP extension's plugin side, which a plugin that offers `IHostKey` registers.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct PluginHostKey(RawExtension<PluginExtensionSide, RawPluginHostKey>);

// SAFETY: `RawPluginHostKey` is `repr(C)` and laid out as the extension's plugin struct.
unsafe impl Extension for PluginHostKey {
    const IDENTIFIERS: &[&CStr] = &[HOST_KEY];
    type ExtensionSide = PluginExtensionSide;

    unsafe fn from_raw(raw: RawExtension<Self::ExtensionSide>) -> Self {
        // SAFETY: the caller upholds that the pointer is of this extension's type.
        Self(unsafe { raw.cast() })
    }
}

/// The CLAP extension's host side.
#[derive(Clone, Copy)]
pub(crate) struct HostHostKey(RawExtension<HostExtensionSide, RawHostHostKey>);

// SAFETY: `RawHostHostKey` is `repr(C)` and laid out as the extension's host struct.
unsafe impl Extension for HostHostKey {
    const IDENTIFIERS: &[&CStr] = &[HOST_KEY];
    type ExtensionSide = HostExtensionSide;

    unsafe fn from_raw(raw: RawExtension<Self::ExtensionSide>) -> Self {
        // SAFETY: the caller upholds that the pointer is of this extension's type.
        Self(unsafe { raw.cast() })
    }
}

impl HostHostKey {
    /// Tells the host `wanted` may have changed, on the main thread.
    pub(crate) fn changed(&self, host: &mut HostMainThreadHandle) {
        if let Some(changed) = host.use_extension(&self.0).changed {
            // SAFETY: the host's own function, given its own pointer, on the main thread.
            unsafe { changed(std::ptr::from_ref(host.as_raw()).cast::<c_void>()) }
        }
    }
}

/// What the plugin answers on the main thread.
pub(crate) trait PluginHostKeyImpl {
    /// The key parameter's CLAP id.
    fn key_param(&mut self) -> Option<u32>;
    /// Whether the plugin plays by the key now.
    fn key_wanted(&mut self) -> bool;
}

// SAFETY: `RawPluginHostKey` is the extension's plugin struct.
unsafe impl<P> ExtensionImplementation<P> for PluginHostKey
where
    for<'a> P: Plugin<MainThread<'a>: PluginHostKeyImpl>,
{
    const IMPLEMENTATION: RawExtensionImplementation =
        RawExtensionImplementation::new(&RawPluginHostKey {
            param: Some(param_id::<P>),
            wanted: Some(is_wanted::<P>),
        });
}

unsafe extern "C" fn param_id<P>(plugin: *const clap_plugin, id: *mut u32) -> bool
where
    for<'a> P: Plugin<MainThread<'a>: PluginHostKeyImpl>,
{
    if id.is_null() {
        return false;
    }
    // SAFETY: the pointer is this plugin's, called on the main thread; `id` is the host's.
    unsafe {
        PluginWrapper::<P>::handle(plugin, |plugin| {
            let Some(param) = plugin.main_thread().as_mut().key_param() else {
                return Ok(false);
            };
            *id = param;
            Ok(true)
        })
    }
    .unwrap_or(false)
}

unsafe extern "C" fn is_wanted<P>(plugin: *const clap_plugin) -> bool
where
    for<'a> P: Plugin<MainThread<'a>: PluginHostKeyImpl>,
{
    // SAFETY: the pointer is this plugin's, called on the main thread.
    unsafe {
        PluginWrapper::<P>::handle(plugin, |plugin| {
            Ok(plugin.main_thread().as_mut().key_wanted())
        })
    }
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ids_are_the_conventions() {
        // `DECLARE_CLASS_IID (IHostKey, 0x4243E0CA, …)`, as nice-plug declares it.
        let first: [u8; 4] = if cfg!(windows) {
            [0xCA, 0xE0, 0x43, 0x42]
        } else {
            [0x42, 0x43, 0xE0, 0xCA]
        };
        assert_eq!(IHostKey::IID[..4], first);
        assert_eq!(
            IHostKey::IID[8..],
            [0x86, 0x68, 0x1C, 0xDC, 0xF5, 0x7B, 0x7B, 0x7D]
        );
        assert_eq!(
            IHostKeyHandler::IID[8..],
            [0x93, 0x40, 0xF6, 0x4F, 0x27, 0xEC, 0xA2, 0xF0]
        );
    }
}
