//! Two axes that belong together on one spring. A property such as `Offset` moves as a whole then, and
//! the compositor cannot let one of its axes arrive while the other stands still.
use crate::glass::span;
use smooth_motion::Spring;
use std::time::Duration;
use windows::core::*;
use windows::Foundation::{DateTime, IPropertyValue, IPropertyValue_Impl, IReference, IReference_Impl, Point, PropertyType, Rect, Size, TimeSpan};
use windows::Win32::Foundation::TYPE_E_TYPEMISMATCH;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// `PropertyValue` makes references to numbers, but none to vectors.
#[implement(IReference<T>, IPropertyValue)]
struct Boxed<T>(T)
where
    T: RuntimeType + 'static;

impl<T: RuntimeType + 'static> IReference_Impl<T> for Boxed_Impl<T> {
    fn Value(&self) -> Result<T> {
        Ok(self.0.clone())
    }
}

macro_rules! refuse {
    ($($one:ident $many:ident $t:ty),*) => {$(
        fn $one(&self) -> Result<$t> {
            Err(TYPE_E_TYPEMISMATCH.into())
        }
        fn $many(&self, _: &mut Array<$t>) -> Result<()> {
            Err(TYPE_E_TYPEMISMATCH.into())
        }
    )*};
}
impl<T: RuntimeType + 'static> IPropertyValue_Impl for Boxed_Impl<T> {
    fn Type(&self) -> Result<PropertyType> {
        Ok(PropertyType::OtherType)
    }
    fn IsNumericScalar(&self) -> Result<bool> {
        Ok(false)
    }
    fn GetInspectableArray(&self, _: &mut Array<IInspectable>) -> Result<()> {
        Err(TYPE_E_TYPEMISMATCH.into())
    }
    refuse!(
        GetUInt8 GetUInt8Array u8, GetInt16 GetInt16Array i16, GetUInt16 GetUInt16Array u16, GetInt32 GetInt32Array i32,
        GetUInt32 GetUInt32Array u32, GetInt64 GetInt64Array i64, GetUInt64 GetUInt64Array u64, GetSingle GetSingleArray f32,
        GetDouble GetDoubleArray f64, GetChar16 GetChar16Array u16, GetBoolean GetBooleanArray bool, GetString GetStringArray HSTRING,
        GetGuid GetGuidArray GUID, GetDateTime GetDateTimeArray DateTime, GetTimeSpan GetTimeSpanArray TimeSpan,
        GetPoint GetPointArray Point, GetSize GetSizeArray Size, GetRect GetRectArray Rect
    );
}

macro_rules! whole {
    ($t:ty, $put:ident, $go:ident, $keys:ident, $spring:ident) => {
        /// `glass::put` for all axes at once.
        pub fn $put(o: &impl Interface, name: &HSTRING, v: $t) -> Result<()> {
            let o: CompositionObject = o.cast()?;
            let a = o.Compositor()?.$keys()?;
            a.InsertKeyFrame(0.0, v)?;
            a.InsertKeyFrame(1.0, v)?;
            a.SetDuration(span(Duration::from_millis(1)))?;
            o.StartAnimation(name, &a)
        }
        /// `glass::go` for all axes at once; `speed` is one of its own to set out with.
        pub fn $go(o: &impl Interface, name: &HSTRING, from: Option<$t>, to: $t, on: Option<Spring>, after: Duration, speed: Option<$t>) -> Result<()> {
            let o: CompositionObject = o.cast()?;
            let Some(s) = on.filter(|_| from != Some(to)) else {
                return $put(&o, name, to);
            };
            let a = o.Compositor()?.$spring()?;
            a.SetDampingRatio(s.zeta)?;
            a.SetPeriod(span(s.period()))?;
            a.SetFinalValue(&IReference::from(Boxed(to)))?;
            if let Some(f) = from {
                a.SetInitialValue(&IReference::from(Boxed(f)))?;
            }
            if let Some(v) = speed {
                a.SetInitialVelocity(v)?;
            }
            if !after.is_zero() {
                a.SetDelayTime(span(after))?;
                a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            }
            o.StartAnimation(name, &a)
        }
    };
}
whole!(Vector2, put_v2, go_v2, CreateVector2KeyFrameAnimation, CreateSpringVector2Animation);
whole!(Vector3, put_v3, go_v3, CreateVector3KeyFrameAnimation, CreateSpringVector3Animation);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glass::{scale, zoom};
    use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT};

    #[test]
    fn the_compositor_takes_our_vectors() {
        let three = Vector3 { X: 1.0, Y: 2.0, Z: 3.0 };
        assert_eq!(IReference::from(Boxed(three)).Value().unwrap(), three);
        let opts = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(opts) };
        let Ok(c) = Compositor::new() else { return };
        let (v, shape) = (c.CreateContainerVisual().unwrap(), c.CreateRoundedRectangleGeometry().unwrap());
        let (on, wait) = (Some(Spring::new(25.0, 0.78)), Duration::from_millis(20));
        go_v3(&v, h!("Offset"), Some(three), Vector3::default(), on, wait, Some(three)).unwrap();
        go_v3(&v, h!("Offset"), None, three, None, wait, None).unwrap();
        scale(&v, Some(0.3), 1.0, on, wait).unwrap();
        zoom(&v, Some(0.93), 1.0, wait).unwrap();
        for part in [h!("Offset"), h!("Size")] {
            go_v2(&shape, part, None, Vector2 { X: 80.0, Y: 40.0 }, on, Duration::ZERO, None).unwrap();
        }
    }
}
