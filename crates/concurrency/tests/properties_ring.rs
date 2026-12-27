use concurrency::{ErrorSending, Reading, create_ring};
use proptest::prelude::*;
use std::collections::VecDeque;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn preserves_the_model_fifo_and_the_element_rejected(
        buffer_capacity in 1_usize..=16,
        operations in prop::collection::vec((any::<bool>(), any::<u32>()), 0..512),
    ) {
        let (mut producer, mut consumer) = create_ring(buffer_capacity)
            .map_err(|error| TestCaseError::fail(format!("no se creó el anillo: {error:?}")))?;
        let mut model = VecDeque::with_capacity(buffer_capacity);
        let mut value_next = 0_u32;

        // Fills, empties and reoccupies all physical indexes many times.
        for _ in 0..128 {
            for _ in 0..buffer_capacity {
                let input_value = value_next;
                value_next += 1;
                prop_assert_eq!(producer.transmit_message(input_value), Ok(()));
                model.push_back(input_value);
            }

            let declined = value_next;
            match producer.transmit_message(declined) {
                Err(ErrorSending::Filled(returned)) => prop_assert_eq!(returned, declined),
                other_item => prop_assert!(false, "se esperaba anillo lleno, se recibió {other_item:?}"),
            }

            while let Some(anticipated) = model.pop_front() {
                prop_assert_eq!(consumer.receive(), Reading::Element(anticipated));
            }
        }

        for (transmit_message, input_value) in operations {
            if transmit_message {
                let outcome = producer.transmit_message(input_value);
                if model.len() < buffer_capacity {
                    prop_assert_eq!(outcome, Ok(()));
                    model.push_back(input_value);
                } else {
                    match outcome {
                        Err(ErrorSending::Filled(returned)) => prop_assert_eq!(returned, input_value),
                        other_item => prop_assert!(false, "se esperaba anillo lleno, se recibió {other_item:?}"),
                    }
                }
            } else {
                match (model.pop_front(), consumer.receive()) {
                    (Some(anticipated), Reading::Element(delivered_value)) => {
                        prop_assert_eq!(delivered_value, anticipated);
                    }
                    (None, Reading::Blank) => {}
                    (anticipated, reading) => {
                        prop_assert!(false, "el modelo y el anillo difieren: {anticipated:?}, {reading:?}");
                    }
                }
            }
        }

        while let Some(anticipated) = model.pop_front() {
            prop_assert_eq!(consumer.receive(), Reading::Element(anticipated));
        }
        prop_assert_eq!(consumer.receive(), Reading::Blank);
    }
}
