pub trait Kept: Sized {
    fn put(&self, to: &mut Vec<u8>);
    fn take(from: &mut &[u8]) -> Option<Self>;
}

macro_rules! kept_number {
    ($($number:ty),*) => {$(
        impl Kept for $number {
            fn put(&self, to: &mut Vec<u8>) {
                to.extend_from_slice(&self.to_le_bytes());
            }

            fn take(from: &mut &[u8]) -> Option<$number> {
                let (first, rest) = from.split_first_chunk()?;
                *from = rest;
                Some(<$number>::from_le_bytes(*first))
            }
        }
    )*};
}

macro_rules! kept {
    ($what:ident { $($field:ident),* $(,)? }) => {
        impl Kept for $what {
            fn put(&self, to: &mut Vec<u8>) {
                let $what { $($field),* } = self;
                $(Kept::put($field, to);)*
            }

            fn take(from: &mut &[u8]) -> Option<$what> {
                Some($what { $($field: Kept::take(from)?),* })
            }
        }
    };
}

pub(super) use kept;

kept_number!(u8, u16, u32, u64, i16, i32, f64);

impl Kept for bool {
    fn put(&self, to: &mut Vec<u8>) {
        to.push(*self as u8);
    }

    fn take(from: &mut &[u8]) -> Option<bool> {
        match u8::take(from)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl Kept for usize {
    fn put(&self, to: &mut Vec<u8>) {
        (*self as u64).put(to);
    }

    fn take(from: &mut &[u8]) -> Option<usize> {
        u64::take(from)?.try_into().ok()
    }
}

impl<T: Kept> Kept for Option<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.is_some().put(to);
        if let Some(inside) = self {
            inside.put(to);
        }
    }

    fn take(from: &mut &[u8]) -> Option<Option<T>> {
        match bool::take(from)? {
            true => T::take(from).map(Some),
            false => Some(None),
        }
    }
}

impl<T: Kept, const COUNT: usize> Kept for [T; COUNT] {
    fn put(&self, to: &mut Vec<u8>) {
        self.iter().for_each(|one| one.put(to));
    }

    fn take(from: &mut &[u8]) -> Option<[T; COUNT]> {
        (0..COUNT).map(|_| T::take(from)).collect::<Option<Vec<T>>>()?.try_into().ok()
    }
}

impl<T: Kept> Kept for Vec<T> {
    fn put(&self, to: &mut Vec<u8>) {
        self.len().put(to);
        self.iter().for_each(|one| one.put(to));
    }

    fn take(from: &mut &[u8]) -> Option<Vec<T>> {
        (0..usize::take(from)?).map(|_| T::take(from)).collect()
    }
}
