#![allow(non_snake_case, clippy::missing_safety_doc)]
use objc2::{
    Encode, Encoding, RefEncode, extern_class, extern_methods, extern_protocol,
    rc::{Allocated, Retained},
};
use objc2_foundation::{NSObject, NSObjectProtocol};
use objc2_fs_kit::{FSFileName, FSItem, FSItemAttributes};

extern_protocol!(
    pub(crate) unsafe trait FSVolumeHandler: NSObjectProtocol {}
);
extern_protocol!(
    pub(crate) unsafe trait FSVolumeReadWriteHandler: NSObjectProtocol {}
);
extern_protocol!(
    pub(crate) unsafe trait FSVolumeDataCacheHandler: NSObjectProtocol {}
);

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FSDataCacheMode(pub isize);
impl FSDataCacheMode {
    pub const NONE: Self = Self(0);
    pub const READ_WRITE_WITH_CACHE: Self = Self(2);
}
unsafe impl Encode for FSDataCacheMode {
    const ENCODING: Encoding = isize::ENCODING;
}
unsafe impl RefEncode for FSDataCacheMode {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FSKernelCacheCoherencyType(pub isize);
impl FSKernelCacheCoherencyType {
    pub const NO_CACHE: Self = Self(0);
    pub const READ_CACHE: Self = Self(1);
    pub const WRITE_THROUGH: Self = Self(2);
}
unsafe impl Encode for FSKernelCacheCoherencyType {
    const ENCODING: Encoding = isize::ENCODING;
}
unsafe impl RefEncode for FSKernelCacheCoherencyType {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub struct FSContext;
);

extern_class!(
    #[unsafe(super(NSObject))]
    pub struct FSFreeSpace;
);
impl FSFreeSpace {
    extern_methods!(
        #[unsafe(method(noUpdate))]
        pub fn noUpdate() -> Retained<Self>;
    );
}

extern_class!(
    #[unsafe(super(NSObject))]
    pub struct FSVolumeHandlerResult;
);

macro_rules! results {
    ($($name:ident $({ [$($sel:tt)*] fn $method:ident($($arg:ident: $ty:ty),*) })?;)*) => {
        $(
            extern_class!(
                #[unsafe(super(FSVolumeHandlerResult, NSObject))]
                pub struct $name;
            );
            $(
                impl $name {
                    extern_methods!(
                        #[unsafe(method($($sel)*))]
                        pub fn $method(this: Allocated<Self>, $($arg: $ty),*) -> Option<Retained<Self>>;
                    );
                }
            )?
        )*
    };
}

results! {
    FSActivateResult { [initWithRootItem:] fn initWithRootItem(root: &FSItem) };
    FSLookupItemResult {
        [initWithFoundItem:itemName:itemAttributes:]
        fn initWithFoundItem(item: &FSItem, name: &FSFileName, attributes: &FSItemAttributes)
    };
    FSCreateItemResult {
        [initWithNewItem:newItemName:newItemAttributes:directoryAttributes:freeSpace:]
        fn initWithNewItem(
            item: &FSItem,
            name: &FSFileName,
            attributes: &FSItemAttributes,
            directory: &FSItemAttributes,
            free: Option<&FSFreeSpace>
        )
    };
    FSCreateLinkResult;
    FSRenameItemResult {
        [initWithNewName:renamedItemAttributes:sourceDirectoryAttributes:destinationDirectoryAttributes:overItemAttributes:freeSpace:]
        fn initWithNewName(
            name: &FSFileName,
            attributes: &FSItemAttributes,
            source: &FSItemAttributes,
            destination: &FSItemAttributes,
            over: Option<&FSItemAttributes>,
            free: Option<&FSFreeSpace>
        )
    };
    FSRemoveItemResult {
        [initWithItemAttributes:directoryAttributes:freeSpace:]
        fn initWithItemAttributes(
            attributes: &FSItemAttributes,
            directory: &FSItemAttributes,
            free: Option<&FSFreeSpace>
        )
    };
    FSGetAttributesResult { [initWithAttributes:] fn initWithAttributes(attributes: &FSItemAttributes) };
    FSSetAttributesResult {
        [initWithAttributes:freeSpace:]
        fn initWithAttributes(attributes: &FSItemAttributes, free: Option<&FSFreeSpace>)
    };
    FSEnumerateDirectoryResult { [initWithVerifier:] fn initWithVerifier(verifier: u64) };
    FSReadSymlinkResult {
        [initWithContents:symlinkAttributes:]
        fn initWithContents(contents: &FSFileName, attributes: &FSItemAttributes)
    };
    FSReadFileResult {
        [initWithBytesRead:itemAttributes:]
        fn initWithBytesRead(count: usize, attributes: &FSItemAttributes)
    };
    FSWriteFileResult {
        [initWithBytesWritten:itemAttributes:freeSpace:]
        fn initWithBytesWritten(count: usize, attributes: &FSItemAttributes, free: Option<&FSFreeSpace>)
    };
    FSOpenItemResult {
        [initWithGrantedCoherency:]
        fn initWithGrantedCoherency(coherency: FSKernelCacheCoherencyType)
    };
    FSUpgradeItemResult {
        [initWithGrantedCoherency:]
        fn initWithGrantedCoherency(coherency: FSKernelCacheCoherencyType)
    };
}

extern_class!(
    #[unsafe(super(FSCreateItemResult, FSVolumeHandlerResult, NSObject))]
    pub struct FSCreateSymlinkResult;
);
