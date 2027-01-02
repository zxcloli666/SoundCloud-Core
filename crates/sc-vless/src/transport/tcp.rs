use crate::transport::{AsyncIo, BoxStream};

pub fn wrap_tcp<S: AsyncIo + 'static>(stream: S) -> BoxStream {
    Box::new(stream)
}
