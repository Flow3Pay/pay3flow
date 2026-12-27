//! NEAR key material and NEP-141 transfers built with `near-api-types`
//! (spec §5.1.1): implicit account ids, Borsh-serialized transactions and the
//! `ft_transfer` action all come from the SDK types.
use super::WalletMaterial;
use crate::otc::error::{invalid, Result};
use near_api_types::crypto::public_key::ED25519PublicKey;
use near_api_types::crypto::secret_key::ED25519SecretKey;
use near_api_types::transaction::actions::{FunctionCallAction, TransferAction};
use near_api_types::transaction::{SignedTransaction, Transaction, TransactionV0};
use near_api_types::{AccountId, Action, CryptoHash, NearGas, NearToken, PublicKey, SecretKey};

/// A NEP-141 `ft_transfer` from the temp wallet to a payee main wallet.
pub(crate) struct FtTransfer {
    /// NEP-141 token contract account.
    pub receiver_id: String,
    /// Payee account that receives the tokens.
    pub recipient_id: String,
    pub amount: u128,
    pub gas: u64,
    /// Access-key nonce read from the chain.
    pub nonce: u64,
    pub block_hash: [u8; 32],
    pub memo: Option<String>,
    pub storage_deposit: Option<u128>,
}

/// Implicit account id: the hex encoding of the ed25519 public key, which NEAR
/// itself treats as the account name for a key-only account.
pub(crate) fn address(public_key: &[u8]) -> Result<String> {
    if public_key.len() != 32 {
        return Err(invalid("NEAR public key has the wrong length"));
    }
    Ok(super::super::wallet::hex(public_key))
}

/// NEAR public key in `ed25519:<base58>` form used by RPC access-key queries.
pub(crate) fn public_key_string(public_key: &[u8]) -> Result<String> {
    if public_key.len() != 32 {
        return Err(invalid("NEAR public key has the wrong length"));
    }
    Ok(format!(
        "ed25519:{}",
        bs58::encode(public_key).into_string()
    ))
}

/// A native NEAR transfer from the temp wallet to another account.
pub(crate) struct NearNativeTransfer {
    pub to: String,
    pub amount_yocto: u128,
    pub gas: u64,
    pub nonce: u64,
    pub block_hash: [u8; 32],
}

impl WalletMaterial {
    pub(crate) fn sign_near_native_transfer(
        &self,
        transfer: &NearNativeTransfer,
    ) -> Result<(String, Vec<u8>)> {
        if self.chain() != super::Chain::Near {
            return Err(invalid(
                "NEAR native transfers require a NEAR temporary wallet",
            ));
        }
        if transfer.amount_yocto == 0 {
            return Err(invalid("NEAR transfer amount must be positive"));
        }
        let action = near_api_types::Action::Transfer(TransferAction {
            deposit: near_api_types::NearToken::from_yoctonear(transfer.amount_yocto),
        });
        self.sign_near_action(&transfer.to, transfer.nonce, transfer.block_hash, action)
    }

    /// Release implicit account storage as well as the spendable balance.
    pub(crate) fn sign_near_return(
        &self,
        treasury: &str,
        nonce: u64,
        block_hash: [u8; 32],
    ) -> Result<(String, Vec<u8>)> {
        let action =
            Action::DeleteAccount(near_api_types::transaction::actions::DeleteAccountAction {
                beneficiary_id: treasury
                    .parse()
                    .map_err(|_| invalid("invalid NEAR treasury"))?,
            });
        self.sign_near_action(&self.address()?, nonce, block_hash, action)
    }

    fn sign_near_action(
        &self,
        to: &str,
        nonce: u64,
        block_hash: [u8; 32],
        action: Action,
    ) -> Result<(String, Vec<u8>)> {
        if self.chain() != super::Chain::Near {
            return Err(invalid("expected NEAR wallet"));
        }
        let public = self.public_key()?;
        let public: [u8; 32] = public
            .try_into()
            .map_err(|_| invalid("NEAR public key has the wrong length"))?;
        let seed = self.ed25519_secret()?;
        let secret = near_api_types::crypto::secret_key::SecretKey::ED25519(
            near_api_types::crypto::secret_key::ED25519SecretKey::from_secret_key(*seed),
        );
        let transaction = near_api_types::transaction::Transaction::V0(
            near_api_types::transaction::TransactionV0 {
                signer_id: self
                    .address()?
                    .parse::<near_api_types::AccountId>()
                    .map_err(|_| invalid("temporary wallet account id is invalid"))?,
                public_key: near_api_types::PublicKey::ED25519(
                    near_api_types::crypto::public_key::ED25519PublicKey(public),
                ),
                nonce,
                receiver_id: to
                    .parse::<near_api_types::AccountId>()
                    .map_err(|_| invalid("NEAR recipient account is invalid"))?,
                block_hash: near_api_types::CryptoHash(block_hash),
                actions: vec![action],
            },
        );
        let signature = secret.sign(transaction.get_hash());
        let signed = near_api_types::transaction::SignedTransaction::new(signature, transaction);
        let hash = bs58::encode(signed.transaction.get_hash().0).into_string();
        let bytes = borsh::to_vec(&signed)
            .map_err(|_| invalid("NEAR transaction could not be serialized"))?;
        Ok((hash, bytes))
    }
}

impl WalletMaterial {
    fn near_ft_transfer(&self, transfer: &FtTransfer) -> Result<SignedTransaction> {
        if self.chain() != super::Chain::Near {
            return Err(invalid("NEP-141 transfers require a NEAR temporary wallet"));
        }
        if transfer.amount == 0 {
            return Err(invalid("NEP-141 transfer amount must be positive"));
        }
        let public = self.public_key()?;
        let public: [u8; 32] = public
            .try_into()
            .map_err(|_| invalid("NEAR public key has the wrong length"))?;
        let seed = self.ed25519_secret()?;
        let secret = SecretKey::ED25519(ED25519SecretKey::from_secret_key(*seed));
        let args = serde_json::to_vec(&serde_json::json!({
            "receiver_id": transfer.recipient_id,
            "amount": transfer.amount.to_string(),
            "memo": transfer.memo,
        }))
        .map_err(|_| invalid("NEP-141 arguments could not be encoded"))?;
        let mut actions = Vec::with_capacity(2);
        if let Some(deposit) = transfer.storage_deposit {
            let args = serde_json::to_vec(&serde_json::json!({
                "account_id": transfer.recipient_id,
                "registration_only": true,
            }))
            .map_err(|_| invalid("NEAR storage-deposit arguments could not be encoded"))?;
            actions.push(Action::FunctionCall(Box::new(FunctionCallAction {
                method_name: "storage_deposit".to_string(),
                args,
                gas: NearGas::from_gas(transfer.gas),
                deposit: NearToken::from_yoctonear(deposit),
            })));
        }
        actions.push(Action::FunctionCall(Box::new(FunctionCallAction {
            method_name: "ft_transfer".to_string(),
            args,
            gas: NearGas::from_gas(transfer.gas),
            deposit: NearToken::from_yoctonear(1),
        })));
        let transaction = Transaction::V0(TransactionV0 {
            signer_id: self
                .address()?
                .parse::<AccountId>()
                .map_err(|_| invalid("temporary wallet account id is invalid"))?,
            public_key: PublicKey::ED25519(ED25519PublicKey(public)),
            nonce: transfer.nonce,
            receiver_id: transfer
                .receiver_id
                .parse::<AccountId>()
                .map_err(|_| invalid("NEP-141 token account is invalid"))?,
            block_hash: CryptoHash(transfer.block_hash),
            actions,
        });
        let signature = secret.sign(transaction.get_hash());
        Ok(SignedTransaction::new(signature, transaction))
    }

    /// Borsh bytes of a signed `ft_transfer`, the form the RPC accepts.
    pub(crate) fn sign_near_ft_transfer(&self, transfer: &FtTransfer) -> Result<Vec<u8>> {
        Ok(self.sign_near_ft_transfer_with_hash(transfer)?.1)
    }

    /// The transaction hash together with the signed envelope. The hash is
    /// what the settlement state machine polls, and it must be known before
    /// broadcast so a lost RPC response cannot cause a second transfer.
    pub(crate) fn sign_near_ft_transfer_with_hash(
        &self,
        transfer: &FtTransfer,
    ) -> Result<(String, Vec<u8>)> {
        let signed = self.near_ft_transfer(transfer)?;
        let hash = bs58::encode(signed.transaction.get_hash().0).into_string();
        let bytes = borsh::to_vec(&signed)
            .map_err(|_| invalid("NEAR transaction could not be serialized"))?;
        Ok((hash, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::super::Chain;
    use super::*;

    fn material() -> WalletMaterial {
        WalletMaterial::from_seed(Chain::Near, &[7u8; 32], 0, false).expect("material")
    }

    #[test]
    fn native_transfer_returns_its_reference_before_broadcast() {
        let material = material();
        let transfer = NearNativeTransfer {
            to: "alice.near".into(),
            amount_yocto: 1_000_000_000_000_000_000_000,
            gas: 30_000_000_000_000,
            nonce: 7,
            block_hash: [9u8; 32],
        };
        let (reference, bytes) = material.sign_near_native_transfer(&transfer).unwrap();
        let (again_reference, again_bytes) = material.sign_near_native_transfer(&transfer).unwrap();
        assert_eq!(reference, again_reference);
        assert_eq!(bytes, again_bytes);
        assert!(!reference.is_empty());
        assert!(!bytes.is_empty());
    }

    #[test]
    fn ft_transfer_is_borsh_encoded_and_signed_by_the_sdk() {
        let material = material();
        let transfer = FtTransfer {
            receiver_id: "usdt.near".into(),
            recipient_id: "ab".repeat(32),
            amount: 29_000_000,
            gas: 30_000_000_000_000,
            nonce: 7,
            block_hash: [9u8; 32],
            memo: None,
            storage_deposit: None,
        };
        let signed = material.near_ft_transfer(&transfer).unwrap();
        assert!(signed.signature.verify(
            signed.transaction.get_hash(),
            signed.transaction.public_key()
        ));
        assert_eq!(signed.transaction.nonce(), 7);
        assert_eq!(signed.transaction.receiver_id().as_str(), "usdt.near");
        assert_eq!(
            signed.transaction.signer_id().as_str(),
            material.address().unwrap()
        );
        // The broadcast bytes are the SDK's Borsh encoding of that transaction.
        let bytes = material.sign_near_ft_transfer(&transfer).unwrap();
        assert_eq!(bytes, borsh::to_vec(&signed).unwrap());
        let (hash, signed_bytes) = material.sign_near_ft_transfer_with_hash(&transfer).unwrap();
        assert_eq!(signed_bytes, bytes);
        assert_eq!(
            hash,
            bs58::encode(signed.transaction.get_hash().0).into_string()
        );
    }

    #[test]
    fn storage_deposit_precedes_the_token_transfer_in_one_transaction() {
        let material = material();
        let recipient_id = "ab".repeat(32);
        let storage_deposit = 1_250_000_000_000_000_000_000;
        let signed = material
            .near_ft_transfer(&FtTransfer {
                receiver_id: "usdt.near".into(),
                recipient_id: recipient_id.clone(),
                amount: 29_000_000,
                gas: 30_000_000_000_000,
                nonce: 9,
                block_hash: [4; 32],
                memo: Some("deal".into()),
                storage_deposit: Some(storage_deposit),
            })
            .unwrap();
        let [Action::FunctionCall(register), Action::FunctionCall(transfer)] =
            signed.transaction.actions()
        else {
            panic!("expected storage_deposit followed by ft_transfer");
        };
        assert_eq!(register.method_name, "storage_deposit");
        assert_eq!(register.deposit.as_yoctonear(), storage_deposit);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&register.args).unwrap(),
            serde_json::json!({"account_id": recipient_id, "registration_only": true})
        );
        assert_eq!(transfer.method_name, "ft_transfer");
        assert_eq!(transfer.deposit.as_yoctonear(), 1);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&transfer.args).unwrap(),
            serde_json::json!({"receiver_id": recipient_id, "amount": "29000000", "memo": "deal"})
        );
    }
}
