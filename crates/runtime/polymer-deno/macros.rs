macro_rules! service_messages {
    (
        $(#[$service_attr:meta])*
        pub struct $service:ident($error:ty) {$(
            $(#[$attr:meta])*
            $field:ident: $message:ident $({ $($name:ident: $ty:ty),* $(,)? })? -> $output:ty,
        )*}
    ) => {
        $(#[$service_attr])*
        #[derive(Clone, Debug)]
        pub struct $service {
            $(pub $field: actix::Recipient<$message>,)*
        }

        impl $service {
            pub fn from_actor<A>(actor: &actix::Addr<A>) -> Self
            where
                A: actix::Actor $(+ actix::Handler<$message>)*,
                $(A::Context: actix::dev::ToEnvelope<A, $message>,)*
            {
                Self {
                    $($field: actor.clone().recipient(),)*
                }
            }
        }

        $(
            service_messages!(@struct $(#[$attr])* $message $({ $($name: $ty),* })?);

            impl actix::Message for $message {
                type Result = Result<$output, $error>;
            }
        )*
    };
    (@struct $(#[$attr:meta])* $message:ident) => {
        $(#[$attr])*
        #[derive(Debug)]
        pub struct $message;
    };
    (@struct $(#[$attr:meta])* $message:ident { $($name:ident: $ty:ty),* }) => {
        $(#[$attr])*
        #[derive(Debug)]
        pub struct $message {
            $(pub $name: $ty,)*
        }
    };
}

macro_rules! service_ops {
    ($service:ident::$accessor:ident; $(
        $(#[$output_attr:ident])?
        fn $op:ident($($params:tt)*) -> [$($output:tt)+] = $recipient:ident($($message:tt)+);
    )*) => {
        impl $service {
            fn from_state(state: &Rc<RefCell<OpState>>) -> Result<Self, JsErrorBox> {
                let host = state
                    .borrow()
                    .borrow::<::std::sync::Arc<dyn $crate::polymer::PolymerHost>>()
                    .clone();
                host.$accessor().map_err(JsErrorBox::generic)
            }
        }

        $(
            #[op2]
            $(#[$output_attr])?
            pub(super) async fn $op(
                state: Rc<RefCell<OpState>>,
                $($params)*
            ) -> Result<$($output)+, JsErrorBox> {
                $service::from_state(&state)?
                    .$recipient
                    .call($($message)+)
                    .await
            }
        )*
    };
}

macro_rules! host_ops {
    () => {};
    (@error) => { JsErrorBox::generic };
    (@error $error:ident) => { JsErrorBox::$error };
    (
        #[op2]
        $(#[$output_attr:ident])?
        async fn $op:ident($($params:tt)*) -> [$($output:tt)+]
            = $method:ident($($args:tt)*) $(as $error:ident)?;
        $($rest:tt)*
    ) => {
        #[op2]
        $(#[$output_attr])?
        async fn $op(
            state: Rc<RefCell<OpState>>,
            $($params)*
        ) -> Result<$($output)+, JsErrorBox> {
            let host = state.borrow().borrow::<Arc<dyn PolymerHost>>().clone();
            host.$method($($args)*)
                .await
                .map_err(host_ops!(@error $($error)?))
        }

        host_ops!($($rest)*);
    };
    (
        #[op2 $(($flag:ident))?]
        $(#[$output_attr:ident])?
        fn $op:ident($($params:tt)*) $(-> [$($output:tt)+])? = $method:ident($($args:tt)*);
        $($rest:tt)*
    ) => {
        #[op2 $(($flag))?]
        $(#[$output_attr])?
        fn $op(state: &mut OpState, $($params)*) $(-> $($output)+)? {
            state.borrow::<Arc<dyn PolymerHost>>().$method($($args)*)
        }

        host_ops!($($rest)*);
    };
}
