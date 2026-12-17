//! Impresoras, impresión y PDF con la API de Windows y WebView2. Sólo depende de `windows` y `webview2-com` (sin
//! Tauri): así se comprueba con `cargo check --target x86_64-pc-windows-msvc` en un crate aparte.
//!
//! Lo que toca el WebView2 se llama desde el hilo de la interfaz (`with_webview`) y termina por `fin`.

use std::path::Path;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2Environment6,
    ICoreWebView2PrintSettings, ICoreWebView2PrintSettings2, ICoreWebView2Settings3,
    ICoreWebView2_16, ICoreWebView2_7, COREWEBVIEW2_PRINT_STATUS,
    COREWEBVIEW2_PRINT_STATUS_PRINTER_UNAVAILABLE, COREWEBVIEW2_PRINT_STATUS_SUCCEEDED,
};
use webview2_com::{PrintCompletedHandler, PrintToPdfCompletedHandler};
use windows::core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::DEVMODEW;
use windows::Win32::Graphics::Printing::{
    EnumPrintersW, GetDefaultPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
    PRINTER_INFO_4W,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, PrintDlgW, DEVNAMES, PD_NOPAGENUMS, PD_NOSELECTION,
    PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW,
};

use super::externo::ResultadoImpresion;
use super::logica::{ArgumentosImpresion, ArgumentosPdf, Pagina};

fn texto(e: windows::core::Error) -> String {
    e.message().to_string()
}

fn de_utf16(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { p.to_string().unwrap_or_default() }
}

/// Impresoras instaladas (locales y de red) con la predeterminada marcada.
pub fn impresoras() -> Result<Vec<(String, bool)>, String> {
    let predeterminada = unsafe {
        let mut n = 0u32;
        let _ = GetDefaultPrinterW(None, &mut n);
        let mut b = vec![0u16; n as usize + 1];
        if n > 0 && GetDefaultPrinterW(Some(PWSTR(b.as_mut_ptr())), &mut n).as_bool() {
            de_utf16(PWSTR(b.as_mut_ptr()))
        } else {
            String::new()
        }
    };
    let banderas = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut necesario, mut cuantas) = (0u32, 0u32);
    unsafe {
        let _ = EnumPrintersW(
            banderas,
            PCWSTR::null(),
            4,
            None,
            &mut necesario,
            &mut cuantas,
        );
    }
    if necesario == 0 {
        return Ok(Vec::new());
    }
    // Alineado como PRINTER_INFO_4W.
    let mut b = vec![0u64; (necesario as usize).div_ceil(8)];
    let bytes = unsafe { std::slice::from_raw_parts_mut(b.as_mut_ptr().cast::<u8>(), b.len() * 8) };
    unsafe {
        EnumPrintersW(
            banderas,
            PCWSTR::null(),
            4,
            Some(bytes),
            &mut necesario,
            &mut cuantas,
        )
    }
    .map_err(texto)?;
    let info = unsafe {
        std::slice::from_raw_parts(b.as_ptr().cast::<PRINTER_INFO_4W>(), cuantas as usize)
    };
    Ok(info
        .iter()
        .map(|i| {
            let n = de_utf16(i.pPrinterName);
            let p = !predeterminada.is_empty() && n == predeterminada;
            (n, p)
        })
        .collect())
}

/// Bloque `DEVNAMES` con sólo el nombre de la impresora (para preseleccionarla en el diálogo).
fn devnames(nombre: &str) -> Option<HGLOBAL> {
    let nombre: Vec<u16> = nombre.encode_utf16().chain([0, 0]).collect();
    let cabecera = std::mem::size_of::<DEVNAMES>() / 2; // en caracteres
    let total = (cabecera + nombre.len()) * 2;
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total).ok()?;
        let p = GlobalLock(h).cast::<u16>();
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return None;
        }
        let d = p.cast::<DEVNAMES>();
        (*d).wDeviceOffset = cabecera as u16;
        (*d).wDriverOffset = (cabecera + nombre.len() - 1) as u16; // cadena vacía
        (*d).wOutputOffset = (cabecera + nombre.len() - 1) as u16;
        std::ptr::copy_nonoverlapping(nombre.as_ptr(), p.add(cabecera), nombre.len());
        let _ = GlobalUnlock(h);
        Some(h)
    }
}

/// Diálogo de impresión del sistema. `Ok(None)` = cancelado; si no, impresora elegida y copias.
pub fn dialogo_impresora(
    padre: isize,
    preseleccion: Option<&str>,
) -> Result<Option<(String, i32)>, String> {
    let mut pd = PRINTDLGW {
        lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
        hwndOwner: HWND(padre as *mut _),
        Flags: PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE,
        nCopies: 1,
        ..Default::default()
    };
    if let Some(n) = preseleccion.and_then(devnames) {
        pd.hDevNames = n;
    }
    let ok = unsafe { PrintDlgW(&mut pd) }.as_bool();
    let resultado = if !ok {
        let e = unsafe { CommDlgExtendedError() };
        if e.0 == 0 {
            Ok(None)
        } else {
            Err(format!("el diálogo de impresión falló (código {})", e.0))
        }
    } else {
        unsafe {
            let mut nombre = String::new();
            if !pd.hDevNames.is_invalid() {
                let p = GlobalLock(pd.hDevNames).cast::<u16>();
                if !p.is_null() {
                    let d = &*p.cast::<DEVNAMES>();
                    nombre = de_utf16(PWSTR(p.add(d.wDeviceOffset as usize)));
                    let _ = GlobalUnlock(pd.hDevNames);
                }
            }
            let mut copias = 1;
            if !pd.hDevMode.is_invalid() {
                let m = GlobalLock(pd.hDevMode).cast::<DEVMODEW>();
                if !m.is_null() {
                    copias = i32::from((*m).Anonymous1.Anonymous1.dmCopies).max(1);
                    let _ = GlobalUnlock(pd.hDevMode);
                }
            }
            if nombre.is_empty() {
                Err("no se pudo leer la impresora elegida".into())
            } else {
                Ok(Some((nombre, copias)))
            }
        }
    };
    unsafe {
        if !pd.hDevNames.is_invalid() {
            let _ = GlobalFree(Some(pd.hDevNames));
        }
        if !pd.hDevMode.is_invalid() {
            let _ = GlobalFree(Some(pd.hDevMode));
        }
    }
    resultado
}

/// Página oculta: sin scripts, sin menú contextual, sin herramientas ni mensajes; después navega al documento.
pub fn preparar_y_navegar(controlador: &ICoreWebView2Controller, url: &str) -> Result<(), String> {
    unsafe {
        let wv = controlador.CoreWebView2().map_err(texto)?;
        let s = wv.Settings().map_err(texto)?;
        s.SetIsScriptEnabled(false).map_err(texto)?;
        s.SetIsWebMessageEnabled(false).map_err(texto)?;
        s.SetAreDefaultContextMenusEnabled(false).map_err(texto)?;
        s.SetAreDevToolsEnabled(false).map_err(texto)?;
        if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
            let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
        }
        wv.Navigate(&HSTRING::from(url)).map_err(texto)
    }
}

fn ajustes(
    entorno: &ICoreWebView2Environment,
    pagina: Option<Pagina>,
    fondos: bool,
    sin_margenes: bool,
) -> Result<ICoreWebView2PrintSettings, String> {
    unsafe {
        let s = entorno
            .cast::<ICoreWebView2Environment6>()
            .map_err(|_| {
                "esta versión de WebView2 no permite imprimir (hace falta la 6 o posterior)"
                    .to_string()
            })?
            .CreatePrintSettings()
            .map_err(texto)?;
        if let Some(p) = pagina {
            s.SetPageWidth(p.ancho).map_err(texto)?;
            s.SetPageHeight(p.alto).map_err(texto)?;
        }
        if sin_margenes {
            for f in [
                ICoreWebView2PrintSettings::SetMarginTop,
                ICoreWebView2PrintSettings::SetMarginBottom,
                ICoreWebView2PrintSettings::SetMarginLeft,
                ICoreWebView2PrintSettings::SetMarginRight,
            ] {
                f(&s, 0.0).map_err(texto)?;
            }
        }
        s.SetShouldPrintBackgrounds(fondos).map_err(texto)?;
        s.SetShouldPrintHeaderAndFooter(false).map_err(texto)?;
        Ok(s)
    }
}

fn motivo(estado: COREWEBVIEW2_PRINT_STATUS) -> ResultadoImpresion {
    if estado == COREWEBVIEW2_PRINT_STATUS_SUCCEEDED {
        ResultadoImpresion {
            ok: true,
            motivo: None,
        }
    } else if estado == COREWEBVIEW2_PRINT_STATUS_PRINTER_UNAVAILABLE {
        ResultadoImpresion {
            ok: false,
            motivo: Some("la impresora no está disponible".into()),
        }
    } else {
        ResultadoImpresion {
            ok: false,
            motivo: Some("la impresión falló".into()),
        }
    }
}

/// Imprime sin diálogo en `a.impresora` (o en la predeterminada). `fin` recibe el resultado.
pub fn imprimir(
    controlador: &ICoreWebView2Controller,
    entorno: &ICoreWebView2Environment,
    a: &ArgumentosImpresion,
    copias: i32,
    fin: impl FnOnce(Result<ResultadoImpresion, String>) + 'static,
) -> Result<(), String> {
    unsafe {
        let wv = controlador
            .CoreWebView2()
            .map_err(texto)?
            .cast::<ICoreWebView2_16>()
            .map_err(|_| {
                "esta versión de WebView2 no permite imprimir (hace falta la 16 o posterior)"
                    .to_string()
            })?;
        let s = ajustes(entorno, a.pagina, a.fondos, a.sin_margenes)?;
        let s2 = s.cast::<ICoreWebView2PrintSettings2>().map_err(texto)?;
        if let Some(n) = &a.impresora {
            s2.SetPrinterName(&HSTRING::from(n.as_str()))
                .map_err(texto)?;
        }
        s2.SetCopies(copias.max(1)).map_err(texto)?;
        let manejador = PrintCompletedHandler::create(Box::new(move |hr, estado| {
            fin(hr.map_err(texto).map(|()| motivo(estado)));
            Ok(())
        }));
        wv.Print(&s, &manejador).map_err(texto)
    }
}

/// Genera el PDF en `ruta`. `fin` recibe el resultado.
pub fn a_pdf(
    controlador: &ICoreWebView2Controller,
    entorno: &ICoreWebView2Environment,
    a: &ArgumentosPdf,
    ruta: &Path,
    fin: impl FnOnce(Result<(), String>) + 'static,
) -> Result<(), String> {
    unsafe {
        let wv = controlador
            .CoreWebView2()
            .map_err(texto)?
            .cast::<ICoreWebView2_7>()
            .map_err(|_| {
                "esta versión de WebView2 no permite generar PDF (hace falta la 7 o posterior)"
                    .to_string()
            })?;
        let s = ajustes(entorno, Some(a.pagina), a.fondos, a.sin_margenes)?;
        let manejador = PrintToPdfCompletedHandler::create(Box::new(move |hr, hecho: bool| {
            fin(hr.map_err(texto).and_then(|()| {
                if hecho {
                    Ok(())
                } else {
                    Err("no se generó el PDF".into())
                }
            }));
            Ok(())
        }));
        let ruta = HSTRING::from(ruta.as_os_str());
        wv.PrintToPdf(&ruta, &s, &manejador).map_err(texto)
    }
}

// Que `BOOL` siga siendo el tipo de la respuesta del PDF (si cambia la firma, que no compile en silencio).
const _: fn(BOOL) -> bool = |b| b.as_bool();
