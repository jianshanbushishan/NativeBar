//! Window-local paint buffers. A redraw reuses the bitmap and selected UI fonts.
use super::*;

#[derive(Default)]
pub(super) struct Surface {
    pub dc: HDC, pub bits: *mut u32,
    bitmap: HBITMAP, original: HGDIOBJ,
    wh: (i32,i32,bool), fonts: Vec<(&'static str,i32,i32,HFONT)>,
}
unsafe fn dib_section(output: HDC, w: i32, h: i32) -> (HBITMAP, *mut u32) {
    let mut bits = null_mut();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let bmp = CreateDIBSection(output, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (bmp, bits.cast())
}

impl Surface {
    pub unsafe fn resize(&mut self, output:HDC, w:i32,h:i32, dib:bool) -> bool {
        if w<1 || h<1 {return false;}
        if self.wh==(w,h,dib) {return true;}
        if self.dc.is_null() {self.dc=CreateCompatibleDC(output);}
        if self.dc.is_null() {return false;}
        let (bitmap,bits)=if dib {dib_section(output,w,h)}else{(CreateCompatibleBitmap(output,w,h),null_mut())};
        if bitmap.is_null(){return false;}
        let old=SelectObject(self.dc,bitmap);
        if self.bitmap.is_null() {self.original=old;} else {DeleteObject(self.bitmap);}
        self.bitmap=bitmap; self.bits=bits; self.wh=(w,h,dib);
        true
    }
    pub unsafe fn font(&mut self, face:&'static str, px:i32, weight:i32)->HFONT{
        if let Some(f)=self.fonts.iter().find(|f| (f.0,f.1,f.2)==(face,px,weight)){return f.3;}
        let f=CreateFontW(-px,0,0,0,weight,0,0,0,1,0,0,5,0,wide(face).as_ptr());
        self.fonts.push((face,px,weight,f));
        f
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null(){ SelectObject(self.dc,self.original); DeleteObject(self.bitmap); }
            if !self.dc.is_null(){ DeleteDC(self.dc); }
            for (_,_,_,font) in self.fonts.drain(..){ DeleteObject(font); }
        }
    }
}