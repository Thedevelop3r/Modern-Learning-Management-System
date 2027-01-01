# Modern LMS — AWS Terraform Example

Example Terraform configuration that provisions the cloud infrastructure required by the Helm chart (`infra/helm/modern-lms/`):

- **VPC** with public and private subnets across 2 availability zones
- **Amazon EKS** cluster with a managed node group
- **Amazon RDS PostgreSQL 16** (encrypted, private subnet, accessible only from EKS nodes)
- **Amazon S3** private bucket with public-access block and AES-256 server-side encryption

## Usage

```bash
cd infra/terraform/aws
terraform init
terraform apply -var="db_password=<strong-password>"
```

After `terraform apply` finishes:

1. Configure `kubectl`:

```bash
aws eks update-kubeconfig --region us-east-1 --name $(terraform output -raw eks_cluster_name)
```

2. Use `postgres_host` and `s3_bucket_name` from `terraform output` to create the Kubernetes Secret and install the Helm chart in `infra/helm/modern-lms/`.
