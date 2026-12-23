use std::path::Path;
use std::sync::Arc;

use kchess_domain::games::human_model::{self, HumanChance};
use shakmaty::Chess;
use tract_onnx::prelude::*;

type Runnable = Arc<TypedRunnableModel>;

pub(super) struct Network {
    model: Runnable,
}

impl Network {
    pub(super) fn read(path: &Path) -> TractResult<Network> {
        let one = || InferenceFact::dt_shape(f32::datum_type(), [1]);
        let board = InferenceFact::dt_shape(
            f32::datum_type(),
            [1, human_model::SQUARES, human_model::PLANES],
        );
        let model = tract_onnx::onnx()
            .with_ignore_output_shapes(true)
            .with_ignore_value_info(true)
            .model_for_path(path)?
            .with_input_fact(0, board)?
            .with_input_fact(1, one())?
            .with_input_fact(2, one())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Network { model })
    }

    pub(super) fn chances(&self, pos: &Chess, rating: u32) -> TractResult<Vec<HumanChance>> {
        let rating = human_model::rating(rating);
        let tokens = Tensor::from_shape(
            &[1, human_model::SQUARES, human_model::PLANES],
            &human_model::tokens(pos),
        )?;
        let answered = self.model.run(tvec!(
            tokens.into(),
            Tensor::from_shape(&[1], &[rating])?.into(),
            Tensor::from_shape(&[1], &[rating])?.into(),
        ))?;
        let policy = answered
            .first()
            .ok_or_else(|| TractError::msg("the model answered nothing"))?
            .cast_to::<f32>()?
            .into_owned();
        let policy: Vec<f32> = policy
            .to_plain_array_view::<f32>()?
            .iter()
            .copied()
            .collect();
        Ok(human_model::chances(pos, &policy))
    }
}
