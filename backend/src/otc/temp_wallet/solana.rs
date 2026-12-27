//! Solana key material and SPL-token transfers built with the split Solana
//! crates (spec §5.1.1). No instruction bytes are hand-encoded here.
use super::WalletMaterial;
use crate::otc::error::{invalid, Result};
use solana_hash::Hash;
use solana_keypair::keypair_from_seed;
use solana_message::Message;
use solana_pubkey::Pubkey;
use solana_transaction::Transaction;

/// An SPL-token transfer between the source and recipient's associated accounts.
pub(crate) struct SplTransfer<'a> {
    pub memo: Option<&'a str>,
    /// The temporary wallet that owns the source token account.
    pub owner: [u8; 32],
    /// Owner of the receiving token account, used when it must be created.
    pub recipient_owner: [u8; 32],
    /// The SPL mint moved by this transfer.
    pub mint: [u8; 32],
    /// Prepends an idempotent associated-token-account creation, so a payee or
    /// treasury that has never held the token can still be paid in one step.
    pub create_recipient_account: bool,
    pub amount: u64,
    pub recent_blockhash: [u8; 32],
}

/// The associated token account of `owner` for `mint`.
pub(crate) fn associated_token_address(owner: &[u8; 32], mint: &[u8; 32]) -> [u8; 32] {
    spl_associated_token_account_interface::address::get_associated_token_address(
        &Pubkey::new_from_array(*owner),
        &Pubkey::new_from_array(*mint),
    )
    .to_bytes()
}

/// The transaction signature of an already signed envelope, which is the
/// reference the settlement state machine polls for confirmation.
pub(crate) fn signature(signed: &[u8]) -> Result<String> {
    let transaction: Transaction = bincode::deserialize(signed)
        .map_err(|_| invalid("signed Solana transaction could not be read"))?;
    transaction
        .signatures
        .first()
        .map(|signature| signature.to_string())
        .ok_or_else(|| invalid("signed Solana transaction carries no signature"))
}

// A legacy wire transaction starts with a nonzero compact signature count.
// The zero prefix identifies our persisted format carrying the expiry height.
const WALLET_ENVELOPE: &[u8] = b"\0OTCSOL\x01";

pub(crate) fn with_expiry(signed: &[u8], last_valid_height: u64) -> Vec<u8> {
    let mut stored = Vec::with_capacity(WALLET_ENVELOPE.len() + 8 + signed.len());
    stored.extend_from_slice(WALLET_ENVELOPE);
    stored.extend_from_slice(&last_valid_height.to_le_bytes());
    stored.extend_from_slice(signed);
    stored
}

pub(crate) fn stored_transaction(stored: &[u8]) -> Result<(&[u8], Option<u64>)> {
    let Some(envelope) = stored.strip_prefix(WALLET_ENVELOPE) else {
        return Ok((stored, None));
    };
    let (height, signed) = envelope
        .split_first_chunk::<8>()
        .ok_or_else(|| invalid("persisted Solana transaction is missing its expiry"))?;
    Ok((signed, Some(u64::from_le_bytes(*height))))
}

/// Check legacy envelopes before replaying or crediting a booked payout.
pub(crate) fn matches_spl_transfer(
    signed: &[u8],
    owner: &[u8; 32],
    recipient: &[u8; 32],
    mint: &[u8; 32],
    amount: u128,
) -> Result<bool> {
    let (signed, _) = stored_transaction(signed)?;
    let transaction: Transaction = bincode::deserialize(signed)
        .map_err(|_| invalid("signed Solana transaction could not be read"))?;
    let message = transaction.message;
    let Some(transfer) = message.instructions.last() else {
        return Ok(false);
    };
    use spl_token_interface::instruction::TokenInstruction;
    let account = |index: usize| {
        transfer.accounts.get(index).and_then(|index| {
            message
                .account_keys
                .get(usize::from(*index))
                .map(|key| key.to_bytes())
        })
    };
    Ok(message
        .account_keys
        .get(usize::from(transfer.program_id_index))
        == Some(&spl_token_interface::id())
        && matches!(TokenInstruction::unpack(&transfer.data), Ok(TokenInstruction::Transfer { amount: actual }) if u128::from(actual) == amount)
        && account(0) == Some(associated_token_address(owner, mint))
        && account(1) == Some(associated_token_address(recipient, mint))
        && account(2) == Some(*owner))
}

pub(crate) fn address(public_key: &[u8]) -> Result<String> {
    let bytes: [u8; 32] = public_key
        .try_into()
        .map_err(|_| invalid("Solana public key has the wrong length"))?;
    Ok(Pubkey::new_from_array(bytes).to_string())
}

/// A native SOL transfer between two wallets.
pub(crate) struct SolTransfer {
    pub from: [u8; 32],
    pub to: [u8; 32],
    pub lamports: u64,
    pub recent_blockhash: [u8; 32],
}

impl WalletMaterial {
    pub(crate) fn sign_sol_transfer(&self, transfer: &SolTransfer) -> Result<Vec<u8>> {
        self.sign_sol_return(transfer, None)
    }

    pub(crate) fn sign_sol_return(
        &self,
        transfer: &SolTransfer,
        close_mint: Option<[u8; 32]>,
    ) -> Result<Vec<u8>> {
        if self.chain() != super::Chain::Solana {
            return Err(invalid("SOL transfers require a Solana temporary wallet"));
        }
        if transfer.lamports == 0 {
            return Err(invalid("SOL transfer amount must be positive"));
        }
        let seed = self.ed25519_secret()?;
        let keypair = keypair_from_seed(seed.as_slice())
            .map_err(|_| invalid("temporary wallet key is invalid"))?;
        let from = Pubkey::new_from_array(transfer.from);
        let to = Pubkey::new_from_array(transfer.to);
        let ix = solana_system_interface::instruction::transfer(&from, &to, transfer.lamports);
        let blockhash = Hash::new_from_array(transfer.recent_blockhash);
        let mut instructions = vec![ix];
        if let Some(mint) = close_mint {
            let ata = Pubkey::new_from_array(associated_token_address(&transfer.from, &mint));
            // SPL rejects a nonempty account, reverting the whole transaction.
            instructions.push(
                spl_token_interface::instruction::close_account(
                    &spl_token_interface::id(),
                    &ata,
                    &to,
                    &from,
                    &[],
                )
                .map_err(|_| invalid("could not close temporary SPL account"))?,
            );
        }
        let message = Message::new_with_blockhash(&instructions, Some(&from), &blockhash);
        let mut transaction = Transaction::new_unsigned(message);
        transaction.sign(&[&keypair], blockhash);
        bincode::serialize(&transaction)
            .map_err(|_| invalid("Solana transaction could not be serialized"))
    }

    pub(crate) fn sign_spl_transfer(&self, transfer: &SplTransfer<'_>) -> Result<Vec<u8>> {
        if self.chain() != super::Chain::Solana {
            return Err(invalid("SPL transfers require a Solana temporary wallet"));
        }
        if transfer.amount == 0 {
            return Err(invalid("SPL transfer amount must be positive"));
        }
        let seed = self.ed25519_secret()?;
        let keypair = keypair_from_seed(seed.as_slice())
            .map_err(|_| invalid("temporary wallet key is invalid"))?;
        let source =
            Pubkey::new_from_array(associated_token_address(&transfer.owner, &transfer.mint));
        let destination = Pubkey::new_from_array(associated_token_address(
            &transfer.recipient_owner,
            &transfer.mint,
        ));
        let owner = Pubkey::new_from_array(transfer.owner);
        let mut instructions = Vec::new();
        if transfer.create_recipient_account {
            instructions.push(
                spl_associated_token_account_interface::instruction::create_associated_token_account_idempotent(
                    &owner,
                    &Pubkey::new_from_array(transfer.recipient_owner),
                    &Pubkey::new_from_array(transfer.mint),
                    &spl_token_interface::id(),
                ),
            );
        }
        if let Some(memo) = transfer.memo {
            // Use the same SPL Memo program as the wallet handoff. Keep the
            // token transfer last so persisted envelopes remain verifiable.
            instructions.push(solana_instruction::Instruction {
                program_id: "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"
                    .parse()
                    .map_err(|_| invalid("invalid SPL memo program"))?,
                accounts: Vec::new(),
                data: memo.as_bytes().to_vec(),
            });
        }
        let built = spl_token_interface::instruction::transfer(
            &spl_token_interface::id(),
            &source,
            &destination,
            &owner,
            &[],
            transfer.amount,
        )
        .map_err(|_| invalid("SPL transfer instruction could not be built"))?;
        instructions.push(built);
        let blockhash = Hash::new_from_array(transfer.recent_blockhash);
        let message = Message::new_with_blockhash(&instructions, Some(&owner), &blockhash);
        let mut transaction = Transaction::new_unsigned(message);
        transaction.sign(&[&keypair], blockhash);
        bincode::serialize(&transaction)
            .map_err(|_| invalid("Solana transaction could not be serialized"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::Chain;
    use super::*;

    fn material() -> WalletMaterial {
        WalletMaterial::from_seed(Chain::Solana, &[7u8; 32], 0, false).expect("material")
    }

    #[test]
    fn native_gas_transfer_has_a_stable_reference_before_broadcast() {
        let material = material();
        let owner: [u8; 32] = material.public_key().unwrap().try_into().unwrap();
        let transfer = SolTransfer {
            from: owner,
            to: [9u8; 32],
            lamports: 500_000,
            recent_blockhash: [5u8; 32],
        };
        let signed = material.sign_sol_transfer(&transfer).unwrap();
        let transaction: Transaction = bincode::deserialize(&signed).unwrap();
        assert_eq!(transaction.message.instructions.len(), 1);
        assert_eq!(transaction.message.account_keys[0].to_bytes(), owner);
        assert!(transaction.signatures[0].verify(
            transaction.message.account_keys[0].as_ref(),
            &transaction.message_data(),
        ));
        let reference = signature(&signed).unwrap();
        let stored = with_expiry(&signed, 123);
        assert_eq!(
            stored_transaction(&stored).unwrap(),
            (signed.as_slice(), Some(123))
        );
        assert_eq!(
            stored_transaction(&signed).unwrap(),
            (signed.as_slice(), None)
        );
        assert_eq!(
            reference,
            signature(&material.sign_sol_transfer(&transfer).unwrap()).unwrap()
        );
    }

    #[test]
    fn spl_transfer_is_built_and_signed_by_the_sdk() {
        let material = material();
        let owner: [u8; 32] = material.public_key().unwrap().try_into().unwrap();
        let bytes = material
            .sign_spl_transfer(&SplTransfer {
                owner,
                recipient_owner: [9u8; 32],
                mint: [8u8; 32],
                create_recipient_account: false,
                memo: None,
                amount: 29_000_000,
                recent_blockhash: [5u8; 32],
            })
            .unwrap();
        let transaction: Transaction = bincode::deserialize(&bytes).unwrap();
        assert_eq!(transaction.signatures.len(), 1);
        assert_eq!(transaction.message.instructions.len(), 1);
        assert_eq!(transaction.message.account_keys[0].to_bytes(), owner);
        assert!(transaction.signatures[0].verify(
            transaction.message.account_keys[0].as_ref(),
            &transaction.message_data(),
        ));
    }

    #[test]
    fn missing_recipient_account_is_created_idempotently_in_the_same_transaction() {
        let material = material();
        let owner: [u8; 32] = material.public_key().unwrap().try_into().unwrap();
        let mint = [8u8; 32];
        let payee = [9u8; 32];
        let bytes = material
            .sign_spl_transfer(&SplTransfer {
                owner,
                recipient_owner: payee,
                mint,
                create_recipient_account: true,
                memo: Some("00123"),
                amount: 29_000_000,
                recent_blockhash: [5u8; 32],
            })
            .unwrap();
        let transaction: Transaction = bincode::deserialize(&bytes).unwrap();
        assert_eq!(transaction.message.instructions.len(), 3);
        assert_eq!(transaction.message.instructions[1].data, b"00123");
        assert_eq!(
            transaction.message.account_keys
                [usize::from(transaction.message.instructions[0].program_id_index)]
            .to_bytes(),
            Pubkey::new_from_array(
                spl_associated_token_account_interface::program::id().to_bytes()
            )
            .to_bytes(),
        );
        assert!(signature(&bytes).is_ok());
        assert!(matches_spl_transfer(&bytes, &owner, &payee, &mint, 29_000_000).unwrap());
        assert!(!matches_spl_transfer(&bytes, &owner, &[10u8; 32], &mint, 29_000_000).unwrap());
    }
}
