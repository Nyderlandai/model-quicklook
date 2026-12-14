use std::{
    cell::RefCell,
    ffi::c_void,
    mem::size_of,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{copy_nonoverlapping, null_mut},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

use windows::{
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER,
            ERROR_ALREADY_INITIALIZED, S_FALSE, S_OK,
        },
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
        },
        System::Com::{
            IClassFactory, IClassFactory_Impl, IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
        },
        UI::Shell::{
            IThumbnailProvider, IThumbnailProvider_Impl,
            PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl},
            WTS_ALPHATYPE, WTSAT_ARGB, WTSAT_UNKNOWN,
        },
    },
    core::{Error, GUID, HRESULT, IUnknown, Interface, Result, implement},
};

use crate::{MAX_FILE_BYTES, Thumbnail};

const CLSID: GUID = GUID::from_u128(0xeb7151c4_239f_4590_9fa4_6878e2ef1ae3);
static OBJECTS: AtomicUsize = AtomicUsize::new(0);
static LOCKS: AtomicUsize = AtomicUsize::new(0);

struct ModuleObject;

impl ModuleObject {
    fn new() -> Self {
        OBJECTS.fetch_add(1, Relaxed);
        Self
    }
}

impl Drop for ModuleObject {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Relaxed);
    }
}

#[implement(IClassFactory)]
struct Factory {
    _object: ModuleObject,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&IUnknown>,
        iid: *const GUID,
        output: *mut *mut c_void,
    ) -> Result<()> {
        if output.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe { output.write(null_mut()) };
        if iid.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        if outer.is_some() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        let provider: IThumbnailProvider = Provider {
            stream: RefCell::new(None),
            _object: ModuleObject::new(),
        }
        .into();
        unsafe { provider.query(iid, output).ok() }
    }

    fn LockServer(&self, lock: windows::Win32::Foundation::BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Relaxed);
        } else {
            let _ = LOCKS.fetch_update(Relaxed, Relaxed, |count| count.checked_sub(1));
        }
        Ok(())
    }
}

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct Provider {
    stream: RefCell<Option<IStream>>,
    _object: ModuleObject,
}

impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Option<&IStream>, _mode: u32) -> Result<()> {
        let stream = stream.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let mut initialized = self
            .stream
            .try_borrow_mut()
            .map_err(|_| Error::from_hresult(E_FAIL))?;
        if initialized.is_some() {
            return Err(Error::from_hresult(ERROR_ALREADY_INITIALIZED.to_hresult()));
        }
        *initialized = Some(stream.clone());
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(
        &self,
        edge: u32,
        bitmap: *mut HBITMAP,
        alpha: *mut WTS_ALPHATYPE,
    ) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe {
            bitmap.write(HBITMAP::default());
            alpha.write(WTSAT_UNKNOWN);
        }
        let rendered = catch_unwind(AssertUnwindSafe(|| {
            let stream = self
                .stream
                .try_borrow()
                .map_err(|_| Error::from_hresult(E_FAIL))?
                .clone()
                .ok_or_else(|| Error::from_hresult(E_FAIL))?;
            let bytes = read_model(&stream)?;
            let image = crate::render(&bytes, edge).map_err(|_| Error::from_hresult(E_FAIL))?;
            to_bitmap(&image)
        }))
        .map_err(|_| Error::from_hresult(E_FAIL))??;
        unsafe {
            bitmap.write(rendered);
            alpha.write(WTSAT_ARGB);
        }
        Ok(())
    }
}

fn read_model(stream: &IStream) -> Result<Vec<u8>> {
    let mut stat = STATSTG::default();
    if unsafe { stream.Stat(&mut stat, STATFLAG_NONAME) }.is_ok()
        && stat.cbSize > MAX_FILE_BYTES as u64
    {
        return Err(Error::from_hresult(E_FAIL));
    }
    unsafe { stream.Seek(0, STREAM_SEEK_SET, None)? };
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 32 * 1024];
    loop {
        let mut count = 0u32;
        unsafe {
            stream
                .Read(
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    Some(&mut count),
                )
                .ok()?
        };
        if count == 0 {
            return Ok(bytes);
        }
        let count = count as usize;
        if count > buffer.len() || bytes.len().saturating_add(count) > MAX_FILE_BYTES {
            return Err(Error::from_hresult(E_FAIL));
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
}

fn to_bitmap(image: &Thumbnail) -> Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: image.edge as i32,
            biHeight: -(image.edge as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut::<c_void>();
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
    if bits.is_null() {
        let _ = unsafe { windows::Win32::Graphics::Gdi::DeleteObject(bitmap) };
        return Err(Error::from_hresult(E_FAIL));
    }
    unsafe { copy_nonoverlapping(image.bgra.as_ptr(), bits.cast(), image.bgra.len()) };
    Ok(bitmap)
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    output: *mut *mut c_void,
) -> HRESULT {
    if output.is_null() {
        return E_POINTER;
    }
    unsafe { output.write(null_mut()) };
    if clsid.is_null() || iid.is_null() {
        return E_POINTER;
    }
    if unsafe { *clsid } != CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory {
        _object: ModuleObject::new(),
    }
    .into();
    unsafe { factory.query(iid, output) }
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Relaxed) == 0 && LOCKS.load(Relaxed) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{Graphics::Gdi::DeleteObject, UI::Shell::SHCreateMemStream};

    #[test]
    fn windows_stream_handler_returns_a_real_stl_bitmap() -> Result<()> {
        let stl = b"solid object\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid\n";
        unsafe {
            let stream = SHCreateMemStream(Some(stl)).unwrap();
            let mut raw = null_mut();
            DllGetClassObject(&CLSID, &IClassFactory::IID, &mut raw).ok()?;
            let factory = IClassFactory::from_raw(raw);
            let init: IInitializeWithStream = factory.CreateInstance(None)?;
            init.Initialize(&stream, 0)?;
            assert!(init.Initialize(&stream, 0).is_err());
            let provider: IThumbnailProvider = init.cast()?;
            let mut bitmap = HBITMAP::default();
            let mut alpha = WTSAT_UNKNOWN;
            provider.GetThumbnail(128, &mut bitmap, &mut alpha)?;
            assert!(!bitmap.is_invalid());
            assert!(DeleteObject(bitmap).as_bool());
            assert_eq!(alpha, WTSAT_ARGB);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
        Ok(())
    }
}
